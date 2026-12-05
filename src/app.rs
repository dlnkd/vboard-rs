//! The keyboard: a layer-shell panel driven by the mouse. Text goes through
//! the Wayland input method when a text field is focused, uinput otherwise.

use std::time::{Duration, Instant};

use crate::modifiers::Modifiers as ModState;

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData},
    delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            channel::{self, Channel},
            timer::{TimeoutAction, Timer},
            EventLoop, LoopHandle, RegistrationToken,
        },
        calloop_wayland_source::WaylandSource,
        client::{
            backend::ObjectData,
            globals::registry_queue_init,
            protocol::{wl_callback, wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
            Connection, QueueHandle,
        },
        protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        relative_pointer::{RelativeMotionEvent, RelativePointerHandler, RelativePointerState},
        keyboard::{KeyEvent, KeyboardHandler, Keymap, Keysym, Modifiers, RawModifiers},
        pointer::{cursor_shape::CursorShapeManager, PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use std::sync::Arc;
use tiny_skia::Pixmap;
use wayland_protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1::ZwpRelativePointerV1;
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter};
use wayland_protocols::wp::input_method::zv1::client::{
    zwp_input_method_context_v1::{self, ZwpInputMethodContextV1},
    zwp_input_method_v1::{self, ZwpInputMethodV1},
};

use crate::config::{data_dir, Config, ThemeChoice};
use crate::keymap::{self, SystemKeymap, Typed};
use crate::layout::{self, Key, Kind};
use crate::predict::Predictor;
use crate::render::{copy_to_argb, Renderer, Rgba};
use crate::uinput::Uinput;
use crate::{ipc, kde, tray, Msg};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_INTERVAL: Duration = Duration::from_millis(100);
const SUGGESTION_SLOTS: usize = 5;
const MIN_W: u32 = 420;
const MIN_H: u32 = 170;
/// Upper bound for a saved size, before any output is known to fit it to.
const MAX_SIDE: u32 = 8192;
// zwp_text_input_v1 content purpose / hints
const PURPOSE_PASSWORD: u32 = 8;
const HINT_SENSITIVE: u32 = 0x40 | 0x80;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Key(usize, usize),
    Suggestion(usize),
    Esc,
    Move,
    Resize,
    Hide,
}

enum Drag {
    /// Moved with relative pointer deltas (surface-local positions shift as it moves).
    Move { offset: (f64, f64), start_margin: (i32, i32) },
    /// Moved by absolute positions, for pointers that send no relative motion
    /// (tablets, touchscreens, VM pointers): `grab` is where the handle was
    /// taken, surface-local.
    MoveAbsolute { grab: (f64, f64) },
    /// The top-left corner stays put, so surface-local positions stay valid.
    /// Keeps the keyboard ratio (square keys) unless `free`.
    Resize { start_local: (f64, f64), start_size: (u32, u32), free: bool },
}

struct Palette {
    bg: Rgba,
    key: Rgba,
    key_special: Rgba,
    key_hover: Rgba,
    key_pressed: Rgba,
    accent: Rgba,
    command: Rgba,
    text: Rgba,
    text_dim: Rgba,
    suggestion: Rgba,
    /// Text on accent/command-coloured keys (active modifiers, Caps).
    on_accent: Rgba,
}

const DARK: Palette = Palette {
    bg: Rgba(18, 22, 29, 255),
    key: Rgba(46, 54, 68, 255),
    key_special: Rgba(36, 43, 55, 255),
    key_hover: Rgba(62, 72, 90, 255),
    key_pressed: Rgba(88, 101, 126, 255),
    accent: Rgba(61, 123, 217, 255),
    command: Rgba(194, 40, 40, 255),
    text: Rgba(236, 240, 246, 255),
    text_dim: Rgba(150, 160, 176, 255),
    suggestion: Rgba(30, 36, 47, 255),
    on_accent: Rgba(255, 255, 255, 255),
};

const LIGHT: Palette = Palette {
    bg: Rgba(218, 223, 231, 255),
    key: Rgba(252, 253, 255, 255),
    key_special: Rgba(236, 240, 245, 255),
    key_hover: Rgba(228, 236, 248, 255),
    key_pressed: Rgba(196, 211, 235, 255),
    accent: Rgba(46, 108, 204, 255),
    command: Rgba(194, 40, 40, 255),
    text: Rgba(28, 33, 41, 255),
    text_dim: Rgba(98, 108, 124, 255),
    suggestion: Rgba(232, 236, 242, 255),
    on_accent: Rgba(255, 255, 255, 255),
};

pub struct App {
    conn: Connection,
    qh: QueueHandle<App>,
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    cursor_shapes: Option<CursorShapeManager>,
    cursor_device: Option<WpCursorShapeDeviceV1>,
    loop_handle: LoopHandle<'static, App>,

    layer: Option<LayerSurface>,
    pool: Option<SlotPool>,
    configured: bool,
    width: u32,
    height: u32,
    scale: i32,
    /// Fractional scaling (wp_fractional_scale_v1 + wp_viewporter): KWin's
    /// preferred scale in 120ths, 0 until it says. With it the buffer is drawn
    /// at the exact output scale instead of rounded up and shrunk by KWin.
    fractional_manager: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    fractional: Option<(WpFractionalScaleV1, WpViewport)>,
    scale120: u32,
    frame_pending: bool,
    dirty: bool,
    margin: (i32, i32),

    pointer: Option<wl_pointer::WlPointer>,
    pointer_serial: u32,
    relative_state: RelativePointerState,
    relative_pointer: Option<ZwpRelativePointerV1>,
    /// When relative motion last arrived: a recent one means the pointer is a mouse.
    last_relative: Option<Instant>,
    /// The output the panel is on (from wl_surface.enter); its size bounds the panel.
    panel_output: Option<wl_output::WlOutput>,
    learned_save_pending: bool,
    /// A margin change is in flight; positions until KWin confirms it may be stale.
    move_sync_pending: bool,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer_pos: (f64, f64),
    hover: Option<Target>,
    pressed: Option<Target>,
    drag: Option<Drag>,
    repeat: Option<RegistrationToken>,

    keymap: Option<SystemKeymap>,
    group: u32,
    im_ctx: Option<ZwpInputMethodContextV1>,
    im_serial: Option<u32>,
    /// Focus may have left the client's text field while its context stayed
    /// active (a reset, then a new content type: Kickoff after Tab or a hover
    /// over its categories). Such a client drops commits without a word, so
    /// type keys, which follow focus like a real keyboard, until its text changes.
    im_use_keys: bool,
    im_seen_reset: bool,
    im_content: Option<(u32, u32)>,
    im_text: Option<String>,
    im_sensitive: bool,
    uinput: Uinput,

    rows: [Vec<Key>; layout::ROWS],
    /// On-screen modifiers: tap for one-shot, double-tap to lock.
    mods: ModState,
    double_click: Duration,
    caps: bool,

    predictor: Predictor,
    word: String,
    suggestions: Vec<String>,

    config: Config,
    tray: Option<ksni::blocking::Handle<tray::Tray>>,
    renderer: Renderer,
    hits: Vec<(f32, f32, f32, f32, Target)>,
    /// Desktop prefers dark (from the portal); used when the theme follows the system.
    system_dark: bool,
    exit: bool,
}

// ---------------------------------------------------------------- input method

struct ImData;
struct ImContextData;

/// User data for protocol objects that send no events vboard-rs needs.
struct ProtocolData;

impl Dispatch2<WpFractionalScaleManagerV1, App> for ProtocolData {
    fn event(&self, _: &mut App, _: &WpFractionalScaleManagerV1, _: <WpFractionalScaleManagerV1 as wayland_client::Proxy>::Event, _: &Connection, _: &QueueHandle<App>) {}
}
impl Dispatch2<WpViewporter, App> for ProtocolData {
    fn event(&self, _: &mut App, _: &WpViewporter, _: <WpViewporter as wayland_client::Proxy>::Event, _: &Connection, _: &QueueHandle<App>) {}
}
impl Dispatch2<WpViewport, App> for ProtocolData {
    fn event(&self, _: &mut App, _: &WpViewport, _: <WpViewport as wayland_client::Proxy>::Event, _: &Connection, _: &QueueHandle<App>) {}
}
impl Dispatch2<WpFractionalScaleV1, App> for ProtocolData {
    fn event(&self, app: &mut App, _: &WpFractionalScaleV1, event: wp_fractional_scale_v1::Event, _: &Connection, _: &QueueHandle<App>) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && scale != app.scale120
        {
            app.scale120 = scale;
            app.pool = None;
            app.dirty = true;
        }
    }
}

/// A wl_display.sync after moving the panel: once done, KWin has applied the move.
struct MoveSync;

impl Dispatch2<wl_callback::WlCallback, App> for MoveSync {
    fn event(&self, app: &mut App, _: &wl_callback::WlCallback, _: wl_callback::Event, _: &Connection, _: &QueueHandle<App>) {
        app.move_sync_pending = false;
    }
}

impl Dispatch2<ZwpInputMethodV1, App> for ImData {
    fn event(&self, app: &mut App, _: &ZwpInputMethodV1, event: zwp_input_method_v1::Event, _: &Connection, _: &QueueHandle<App>) {
        match event {
            zwp_input_method_v1::Event::Activate { id } => {
                app.im_ctx = Some(id);
                app.im_serial = None;
                app.reset_im_tracking();
                app.im_sensitive = false;
                app.end_word(false);
            }
            zwp_input_method_v1::Event::Deactivate { context } => {
                if app.im_ctx.as_ref() == Some(&context) {
                    app.im_ctx = None;
                    app.im_serial = None;
                    app.reset_im_tracking();
                    app.end_word(false);
                }
                context.destroy();
            }
            _ => {}
        }
    }

    fn event_created_child(opcode: u16, qh: &QueueHandle<App>) -> Arc<dyn ObjectData> {
        match opcode {
            zwp_input_method_v1::EVT_ACTIVATE_OPCODE => qh.make_data::<ZwpInputMethodContextV1, _>(ImContextData),
            _ => panic!("unexpected child object for zwp_input_method_v1 opcode {opcode}"),
        }
    }
}

impl Dispatch2<ZwpInputMethodContextV1, App> for ImContextData {
    fn event(
        &self,
        app: &mut App,
        ctx: &ZwpInputMethodContextV1,
        event: zwp_input_method_context_v1::Event,
        _: &Connection,
        _: &QueueHandle<App>,
    ) {
        if app.im_ctx.as_ref() != Some(ctx) {
            return;
        }
        match event {
            zwp_input_method_context_v1::Event::CommitState { serial } => app.im_serial = Some(serial),
            zwp_input_method_context_v1::Event::ContentType { hint, purpose } => {
                if app.im_seen_reset && app.im_content.is_some_and(|c| c != (hint, purpose)) {
                    app.im_use_keys = true;
                }
                app.im_content = Some((hint, purpose));
                app.im_sensitive = purpose == PURPOSE_PASSWORD || hint & HINT_SENSITIVE != 0;
            }
            zwp_input_method_context_v1::Event::Reset => {
                app.im_seen_reset = true;
                app.end_word(false);
            }
            zwp_input_method_context_v1::Event::SurroundingText { text, .. } => {
                if app.im_text.as_ref().is_some_and(|t| *t != text) {
                    // The text changed, so a text field has focus again.
                    app.im_use_keys = false;
                }
                app.im_text = Some(text);
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- setup

/// How the app runs: as the keyboard, or once to render a PNG.
pub enum Mode {
    Keyboard { force_visible: bool },
    Render { path: String, theme: ThemeChoice, word: String },
}

/// Render the keyboard with default settings to a PNG (no window, tray or uinput).
pub fn render_png(path: &str, theme: ThemeChoice, word: &str) -> bool {
    run(Mode::Render { path: path.to_string(), theme, word: word.to_string() })
}

/// Returns false if the keyboard couldn't start or a render failed.
pub fn run(mode: Mode) -> bool {
    let keyboard = matches!(mode, Mode::Keyboard { .. });
    let conn = match Connection::connect_to_env() {
        Ok(conn) => conn,
        Err(err) => {
            eprintln!("vboard-rs: cannot connect to a Wayland compositor ({err}). It runs in a KDE Plasma Wayland session.");
            return false;
        }
    };
    let (globals, event_queue) = registry_queue_init::<App>(&conn).expect("registry");
    let qh = event_queue.handle();
    let mut event_loop: EventLoop<App> = EventLoop::try_new().expect("event loop");
    let loop_handle = event_loop.handle();
    WaylandSource::new(conn.clone(), event_queue).insert(loop_handle.clone()).expect("wayland source");

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let Ok(layer_shell) = LayerShell::bind(&globals, &qh) else {
        eprintln!("vboard-rs: this compositor lacks layer-shell (zwlr_layer_shell_v1); KWin 6 has it.");
        return false;
    };
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let cursor_shapes = CursorShapeManager::bind(&globals, &qh).ok();
    if keyboard {
        let input_method = globals.bind::<ZwpInputMethodV1, App, ImData>(&qh, 1..=1, ImData).ok();
        eprintln!(
            "vboard: input method {}",
            if input_method.is_some() { "available (launched by KWin)" } else { "not available; using uinput only" }
        );
    }

    let (tx, rx): (channel::Sender<Msg>, Channel<Msg>) = channel::channel();
    loop_handle
        .insert_source(rx, |event, _, app: &mut App| {
            if let channel::Event::Msg(msg) = event {
                app.handle_msg(msg);
            }
        })
        .expect("channel");
    let config = match &mode {
        Mode::Keyboard { .. } => {
            ipc::listen(tx.clone());
            kde::watch_layout(tx.clone());
            kde::watch_color_scheme(tx.clone());
            Config::load()
        }
        // Default settings, so the image doesn't depend on anyone's config.
        Mode::Render { theme, .. } => Config { theme: *theme, opacity: 1.0, ..Config::default() },
    };
    let words = [data_dir().join("words.txt"), std::path::PathBuf::from("/usr/share/vboard-rs/words.txt")]
        .into_iter()
        .chain(std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("../../data/words.txt"))))
        .find(|path| path.exists());
    // Rendering uses the plain dictionary, never words learned from your typing.
    let learned = if keyboard { data_dir().join("learned.txt") } else { std::path::PathBuf::from("/dev/null") };
    let predictor = Predictor::load(words, learned);
    if predictor.is_empty() {
        eprintln!("vboard: no words.txt found; suggestions disabled");
    }
    let tray = if keyboard {
        tray::spawn(tx, config.start_visible, config.suggestions, config.function_row, config.theme)
    } else {
        None
    };

    let mut app = App {
        conn: conn.clone(),
        qh: qh.clone(),
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        cursor_shapes,
        cursor_device: None,
        loop_handle,
        layer: None,
        pool: None,
        configured: false,
        // A hand-edited or damaged config can hold any size; a zero-sized
        // layer surface is never shown, and a huge one can't be allocated.
        width: config.width.clamp(MIN_W, MAX_SIDE),
        height: config.height.clamp(MIN_H, MAX_SIDE),
        scale: 1,
        fractional_manager: globals.bind(&qh, 1..=1, ProtocolData).ok(),
        viewporter: globals.bind(&qh, 1..=1, ProtocolData).ok(),
        fractional: None,
        scale120: 0,
        frame_pending: false,
        dirty: false,
        margin: (config.x.max(0), config.y.max(0)),
        pointer: None,
        pointer_serial: 0,
        relative_state: RelativePointerState::bind(&globals, &qh),
        relative_pointer: None,
        last_relative: None,
        panel_output: None,
        learned_save_pending: false,
        move_sync_pending: false,
        keyboard: None,
        pointer_pos: (0.0, 0.0),
        hover: None,
        pressed: None,
        drag: None,
        repeat: None,
        keymap: None,
        group: 0,
        im_ctx: None,
        im_use_keys: false,
        im_seen_reset: false,
        im_content: None,
        im_text: None,
        im_serial: None,
        im_sensitive: false,
        uinput: if keyboard { Uinput::new() } else { Uinput::disabled() },
        rows: layout::rows(false, false),
        mods: ModState::default(),
        double_click: crate::config::double_click_interval(),
        caps: false,
        predictor,
        word: String::new(),
        suggestions: Vec::new(),
        config,
        tray,
        renderer: Renderer::new(),
        hits: Vec::new(),
        system_dark: true,
        exit: false,
    };
    let force_visible = match mode {
        Mode::Keyboard { force_visible } => force_visible,
        Mode::Render { path, word, .. } => return render_to_file(&mut app, &mut event_loop, &path, &word),
    };
    if force_visible || app.config.start_visible {
        app.show();
    }
    if !app.uinput.available() {
        // Usually the udev rule (install.sh --system) is missing. Text still
        // works through the input method, but Enter, Backspace and the rest
        // silently wouldn't, and the log is somewhere nobody looks.
        kde::notify(
            "vboard-rs can't use /dev/uinput",
            "Enter, Backspace, arrows, Tab, Esc and shortcuts won't work. Run: sudo ./install/install.sh --system, then log out and back in.",
        );
    }

    while !app.exit {
        if let Err(err) = event_loop.dispatch(None, &mut app) {
            eprintln!("vboard: event loop error: {err}");
            break;
        }
        if app.dirty && !app.frame_pending {
            app.draw();
        }
        let _ = app.conn.flush();
    }
    app.predictor.save();
    app.config.save();
    true
}

fn render_to_file(app: &mut App, event_loop: &mut EventLoop<App>, path: &str, word: &str) -> bool {
    // Wait for the compositor to send the keymap (labels come from it).
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.keymap.is_none() && Instant::now() < deadline {
        if event_loop.dispatch(Some(Duration::from_millis(50)), app).is_err() {
            break;
        }
    }
    if app.keymap.is_none() {
        eprintln!("vboard: no keymap received; can't render labels");
        return false;
    }
    app.width = 1000;
    app.height = layout::proportional_height(1000.0, app.config.function_row).round() as u32;
    app.word = word.to_string();
    app.update_suggestions();
    let Some(pixmap) = app.render_pixmap(1.0) else { return false };
    match pixmap.save_png(path) {
        Ok(()) => {
            eprintln!("vboard: wrote {path} ({}x{})", app.width, app.height);
            true
        }
        Err(err) => {
            eprintln!("vboard: could not write {path}: {err}");
            false
        }
    }
}

// ---------------------------------------------------------------- behaviour

impl App {
    fn handle_msg(&mut self, msg: Msg) {
        match msg {
            Msg::Toggle => {
                if self.layer.is_some() {
                    self.hide();
                } else {
                    self.show();
                }
            }
            Msg::Show => self.show(),
            Msg::Hide => self.hide(),
            Msg::Quit => self.exit = true,
            Msg::Suggestions(on) => {
                self.config.suggestions = on;
                self.config.save();
                self.update_suggestions();
                self.update_tray();
            }
            Msg::Theme(theme) => {
                self.config.theme = theme;
                self.config.save();
                self.dirty = true;
                self.update_tray();
            }
            Msg::SystemDark(dark) => {
                self.system_dark = dark;
                self.dirty = true;
            }
            Msg::FunctionRow(on) => {
                self.config.function_row = on;
                self.config.save();
                self.hover = None;
                self.pressed = None;
                self.stop_repeat();
                self.dirty = true;
                self.update_tray();
            }
            Msg::Group(group) => {
                self.group = group;
                if let Some(km) = self.keymap.as_mut() {
                    km.set_group(group);
                }
                self.refresh_rows();
                self.dirty = true;
            }
        }
    }

    /// Rebuilds the rows for the active layout: with the ISO key left of Z
    /// and right Alt only when that layout needs them.
    fn refresh_rows(&mut self) {
        let iso = self.keymap.as_mut().is_some_and(|km| km.needs_iso_key());
        let altgr = self.keymap.as_ref().is_some_and(|km| km.level3_code() == Some(layout::MOD_ALT_R));
        let rows = layout::rows(iso, altgr);
        if rows.iter().zip(&self.rows).any(|(a, b)| a.len() != b.len()) {
            self.rows = rows;
            self.hover = None;
            self.pressed = None;
            self.stop_repeat();
            self.dirty = true;
        }
    }

    fn show(&mut self) {
        if self.layer.is_some() {
            return;
        }
        self.fit_to_output();
        let surface = self.compositor.create_surface(&self.qh);
        if let (Some(manager), Some(viewporter)) = (&self.fractional_manager, &self.viewporter) {
            self.fractional = Some((
                manager.get_fractional_scale(&surface, &self.qh, ProtocolData),
                viewporter.get_viewport(&surface, &self.qh, ProtocolData),
            ));
        }
        let layer = self.layer_shell.create_layer_surface(&self.qh, surface, Layer::Overlay, Some("vboard"), None);
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_margin(self.margin.1, 0, 0, self.margin.0);
        layer.set_size(self.width, self.height);
        layer.commit();
        self.layer = Some(layer);
        self.configured = false;
        self.frame_pending = false;
        // Saved now: at logout KWin terminates the process, so a later save
        // never comes, and a hide followed by a show would leave the saved
        // config saying hidden.
        self.config.start_visible = true;
        self.config.save();
        self.update_tray();
    }

    /// Destroy the per-surface scaling objects (before the surface goes).
    fn drop_fractional(&mut self) {
        if let Some((fractional, viewport)) = self.fractional.take() {
            fractional.destroy();
            viewport.destroy();
        }
    }

    fn hide(&mut self) {
        if self.layer.is_none() {
            return;
        }
        self.stop_repeat();
        self.drag = None;
        self.pressed = None;
        self.hover = None;
        self.drop_fractional();
        self.layer = None;
        self.panel_output = None;
        self.pool = None;
        self.configured = false;
        self.frame_pending = false;
        self.config.start_visible = false;
        self.config.save();
        self.predictor.save();
        self.update_tray();
    }

    fn update_tray(&self) {
        if let Some(tray) = &self.tray {
            let (visible, suggestions, function_row, theme) =
                (self.layer.is_some(), self.config.suggestions, self.config.function_row, self.config.theme);
            // ksni's blocking update() waits for the D-Bus round-trip; don't
            // stall the Wayland event loop on it.
            let tray = tray.clone();
            std::thread::spawn(move || {
                tray.update(move |t| {
                    t.visible = visible;
                    t.suggestions = suggestions;
                    t.function_row = function_row;
                    t.theme = theme;
                });
            });
        }
    }

    fn active_mods(&self) -> Vec<u16> {
        self.mods.active()
    }

    fn command_active(&self) -> bool {
        self.active_mods().iter().any(|&m| !layout::is_shift(m))
    }

    fn shift_active(&self) -> bool {
        self.active_mods().iter().any(|&m| layout::is_shift(m))
    }

    /// Clear one-shot modifiers after a key press; locked ones stay.
    fn clear_mods(&mut self) {
        self.mods.clear_one_shot();
    }

    /// Type text: through the input method when a text field is focused,
    /// otherwise as uinput key presses on the system layout.
    fn type_text(&mut self, text: &str) {
        if let Some((ctx, serial)) = self.im_target() {
            ctx.commit_string(serial, text.to_string());
            return;
        }
        let Some(km) = self.keymap.as_mut() else { return };
        let level3 = km.level3_code();
        for ch in text.chars() {
            let Some((strokes, _)) = km.plan_char(ch, false) else { continue };
            for stroke in strokes {
                let mut held = Vec::new();
                if stroke.shift {
                    held.push(keymap::shift_code());
                }
                if stroke.level3 {
                    held.extend(level3);
                }
                self.uinput.tap(stroke.code, &held);
            }
        }
    }

    /// The input method context to commit to, unless typing keys is safer.
    fn im_target(&self) -> Option<(ZwpInputMethodContextV1, u32)> {
        match (&self.im_ctx, self.im_serial) {
            (Some(ctx), Some(serial)) if !self.im_use_keys => Some((ctx.clone(), serial)),
            _ => None,
        }
    }

    fn reset_im_tracking(&mut self) {
        self.im_use_keys = false;
        self.im_seen_reset = false;
        self.im_content = None;
        self.im_text = None;
    }

    fn end_word(&mut self, learn: bool) {
        if learn && !self.im_sensitive && self.word.chars().count() > 1 {
            self.predictor.learn(&self.word);
            self.schedule_learned_save();
        }
        self.word.clear();
        self.update_suggestions();
    }

    /// Save learned words a few seconds after a change. They used to be saved
    /// only on hide and on a clean exit, so words learned before the process
    /// was terminated (as KWin does at logout) were lost.
    fn schedule_learned_save(&mut self) {
        if self.learned_save_pending {
            return;
        }
        self.learned_save_pending = true;
        let timer = Timer::from_duration(Duration::from_secs(3));
        let _ = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
            app.learned_save_pending = false;
            app.predictor.save();
            TimeoutAction::Drop
        });
    }

    fn update_suggestions(&mut self) {
        self.suggestions = if self.config.suggestions && !self.im_sensitive && !self.word.is_empty() {
            self.predictor.suggest(&self.word, SUGGESTION_SLOTS)
        } else {
            Vec::new()
        };
        self.dirty = true;
    }

    fn accept_suggestion(&mut self, index: usize) {
        let Some(suggestion) = self.suggestions.get(index).cloned() else { return };
        let typed = std::mem::take(&mut self.word);
        if let Some(rest) = suggestion.strip_prefix(typed.as_str()) {
            self.type_text(&format!("{rest} "));
        } else if let Some((ctx, serial)) = self.im_target() {
            // e.g. "dont" -> "don't": replace the typed word.
            ctx.delete_surrounding_text(-(typed.len() as i32), typed.len() as u32);
            ctx.commit_string(serial, format!("{suggestion} "));
        } else {
            for _ in typed.chars() {
                self.uinput.tap(layout::KEY_BACKSPACE, &[]);
            }
            self.type_text(&format!("{suggestion} "));
        }
        self.word = suggestion;
        self.end_word(true);
        self.clear_mods();
    }

    fn perform_key(&mut self, row: usize, index: usize, shifted_click: bool) {
        let key = self.rows[row][index];
        match key.kind {
            // Gaps get no hit target, so they never reach here.
            Kind::Gap => {}
            Kind::Modifier(_) => {
                self.mods.tap(key.code, Instant::now(), self.double_click);
            }
            Kind::Caps => {
                self.caps = !self.caps;
                if let Some(km) = self.keymap.as_mut() {
                    km.reset_compose();
                }
            }
            Kind::Special(_) => {
                let held = self.active_mods();
                self.uinput.tap(key.code, &held);
                let pending = self.keymap.as_ref().is_some_and(|km| km.compose_pending());
                if key.code == layout::KEY_BACKSPACE && !self.command_active() {
                    if pending {
                        if let Some(km) = self.keymap.as_mut() {
                            km.reset_compose();
                        }
                    } else {
                        self.word.pop();
                        self.update_suggestions();
                    }
                } else {
                    let learn = matches!(key.code, layout::KEY_ENTER | layout::KEY_TAB);
                    self.end_word(learn);
                }
                self.clear_mods();
            }
            Kind::Space | Kind::Char => {
                if self.command_active() || self.keymap.is_none() {
                    let mut held = self.active_mods();
                    if shifted_click && !self.shift_active() {
                        held.push(keymap::shift_code());
                    }
                    self.uinput.tap(key.code, &held);
                    self.end_word(false);
                } else {
                    let shift = shifted_click || self.shift_active();
                    let caps = self.caps;
                    let typed = self.keymap.as_mut().map(|km| km.press(key.code, shift, caps));
                    if let Some(Typed::Text(text)) = typed {
                        self.type_text(&text);
                        if text.chars().all(|c| c.is_alphabetic() || c == '\'') {
                            self.word.push_str(&text);
                            self.update_suggestions();
                        } else {
                            self.end_word(true);
                        }
                    }
                }
                self.clear_mods();
            }
        }
        self.dirty = true;
    }

    fn start_repeat(&mut self, row: usize, index: usize) {
        self.stop_repeat();
        let timer = Timer::from_duration(REPEAT_DELAY);
        self.repeat = self
            .loop_handle
            .insert_source(timer, move |_, _, app: &mut App| {
                app.perform_key(row, index, false);
                TimeoutAction::ToDuration(REPEAT_INTERVAL)
            })
            .ok();
    }

    fn stop_repeat(&mut self) {
        if let Some(token) = self.repeat.take() {
            self.loop_handle.remove(token);
        }
    }

    // ------------------------------------------------------------ geometry

    fn layout_hits(&mut self) {
        let (w, h) = (self.width as f32, self.height as f32);
        let pad = layout::PAD;
        let gap = 4.0;
        let unit = (w - 2.0 * pad) / layout::UNITS;
        // Row 0 is the function row, which can be turned off from the tray.
        let first_row = if self.config.function_row { 0 } else { 1 };
        let weights: f32 = layout::ROW_WEIGHTS[first_row..].iter().sum();
        let strip_h = (h - 2.0 * pad) / (weights + layout::STRIP_WEIGHT) * layout::STRIP_WEIGHT;
        let row_h = (h - 2.0 * pad - strip_h) / weights;
        let mut hits = Vec::new();

        let mut x = pad;
        let mut strip = |width: f32, target: Target, hits: &mut Vec<_>| {
            hits.push((x + gap / 2.0, pad + gap / 2.0, unit * width - gap, strip_h - gap, target));
            x += unit * width;
        };
        strip(1.25, Target::Esc, &mut hits);
        for i in 0..SUGGESTION_SLOTS {
            strip(11.25 / SUGGESTION_SLOTS as f32, Target::Suggestion(i), &mut hits);
        }
        strip(1.0, Target::Move, &mut hits);
        strip(0.75, Target::Resize, &mut hits);
        strip(0.75, Target::Hide, &mut hits);

        let mut y = pad + strip_h;
        for (r, row) in self.rows.iter().enumerate().skip(first_row) {
            let height = row_h * layout::ROW_WEIGHTS[r];
            let mut x = pad;
            for (i, key) in row.iter().enumerate() {
                if key.kind == Kind::Gap {
                    x += unit * key.width;
                    continue;
                }
                hits.push((x + gap / 2.0, y + gap / 2.0, unit * key.width - gap, height - gap, Target::Key(r, i)));
                x += unit * key.width;
            }
            y += height;
        }
        self.hits = hits;
    }

    fn hit(&self, (px, py): (f64, f64)) -> Option<Target> {
        let (px, py) = (px as f32, py as f32);
        self.hits
            .iter()
            .find(|(x, y, w, h, _)| px >= *x && px < x + w && py >= *y && py < y + h)
            .map(|hit| hit.4)
    }

    fn set_cursor(&self, target: Option<Target>) {
        if let Some(device) = &self.cursor_device {
            let shape = match target {
                Some(Target::Move) => Shape::Move,
                Some(Target::Resize) => Shape::NwseResize,
                _ => Shape::Default,
            };
            device.set_shape(self.pointer_serial, shape);
        }
    }

    /// Keeps the panel on the output. After a resolution or scale change, or on
    /// a smaller monitor, the saved position (or size) may no longer fit, and a
    /// panel whose move handle is off-screen can't be dragged back.
    fn fit_to_output(&mut self) {
        if let Some((ow, oh)) = self.output_size() {
            self.fit_to(ow, oh);
        }
    }

    fn fit_to(&mut self, ow: i32, oh: i32) {
        if self.drag.is_some() || ow <= 0 || oh <= 0 {
            return;
        }
        let (mut w, mut h) = (self.width, self.height);
        if w as i32 > ow || h as i32 > oh {
            // Shrink, keeping the panel's shape.
            let f = (ow as f32 / w as f32).min(oh as f32 / h as f32);
            w = ((w as f32 * f).floor() as u32).max(MIN_W.min(ow as u32));
            h = ((h as f32 * f).floor() as u32).max(MIN_H.min(oh as u32));
        }
        let x = self.margin.0.clamp(0, (ow - w as i32).max(0));
        let y = self.margin.1.clamp(0, (oh - h as i32).max(0));
        if (w, h) == (self.width, self.height) && (x, y) == self.margin {
            return;
        }
        self.width = w;
        self.height = h;
        self.margin = (x, y);
        if let Some(layer) = &self.layer {
            layer.set_size(w, h);
            layer.set_margin(y, 0, 0, x);
            layer.commit();
        }
        self.config.x = x;
        self.config.y = y;
        self.config.width = w;
        self.config.height = h;
        self.config.save();
        self.dirty = true;
    }

    /// Logical size of the output the panel is on. Before the compositor has
    /// placed it, only a lone output is a safe guess: with several, the panel
    /// may land on any of them.
    fn output_size(&self) -> Option<(i32, i32)> {
        let output = match &self.panel_output {
            Some(o) => o.clone(),
            None => {
                let mut all = self.output_state.outputs();
                let first = all.next()?;
                if all.next().is_some() {
                    return None;
                }
                first
            }
        };
        self.output_state.info(&output)?.logical_size
    }

    /// The compositor closes the panel when its output goes away. Unless the
    /// user hid it, bring it back on whichever output is left.
    /// With several outputs the panel is fitted once the compositor says which
    /// one it is on (wl_surface.enter). A panel placed entirely off-screen
    /// never gets that, so if it hasn't arrived shortly after mapping, fit to
    /// the smallest output: a position valid there is valid on all of them.
    fn schedule_offscreen_check(&mut self) {
        let timer = Timer::from_duration(Duration::from_millis(500));
        let _ = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
            if app.layer.is_some() && app.panel_output.is_none() {
                let smallest = app
                    .output_state
                    .outputs()
                    .filter_map(|o| app.output_state.info(&o)?.logical_size)
                    .min_by_key(|&(w, h)| w as i64 * h as i64);
                if let Some((w, h)) = smallest {
                    app.fit_to(w, h);
                }
            }
            TimeoutAction::Drop
        });
    }

    fn schedule_reshow(&mut self) {
        let timer = Timer::from_duration(Duration::from_millis(300));
        let _ = self.loop_handle.insert_source(timer, |_, _, app: &mut App| {
            if app.layer.is_none() && app.config.start_visible && app.output_state.outputs().next().is_some() {
                app.show();
            }
            TimeoutAction::Drop
        });
    }

    // ------------------------------------------------------------ drawing

    fn palette(&self) -> &'static Palette {
        match self.config.theme {
            ThemeChoice::Dark => &DARK,
            ThemeChoice::Light => &LIGHT,
            ThemeChoice::System if self.system_dark => &DARK,
            ThemeChoice::System => &LIGHT,
        }
    }

    fn draw(&mut self) {
        let Some(layer) = self.layer.clone() else { return };
        if !self.configured {
            return;
        }
        let fractional = self.fractional.is_some() && self.scale120 > 0;
        let f = if fractional { self.scale120 as f32 / 120.0 } else { self.scale.max(1) as f32 };
        let Some(pixmap) = self.render_pixmap(f) else { return };
        let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);

        let pool = match self.pool.as_mut() {
            Some(pool) => pool,
            None => match SlotPool::new((pw * ph * 4) as usize, &self.shm) {
                Ok(pool) => self.pool.insert(pool),
                Err(err) => {
                    eprintln!("vboard: shm pool: {err}");
                    return;
                }
            },
        };
        let Ok((buffer, canvas)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888) else { return };
        copy_to_argb(&pixmap, canvas);
        let surface = layer.wl_surface();
        match &self.fractional {
            Some((_, viewport)) if fractional => {
                surface.set_buffer_scale(1);
                viewport.set_destination(self.width as i32, self.height as i32);
            }
            _ => surface.set_buffer_scale(self.scale.max(1)),
        }
        surface.damage_buffer(0, 0, pw, ph);
        surface.frame(&self.qh, FrameCallbackData(surface.clone()));
        if buffer.attach_to(surface).is_err() {
            return;
        }
        layer.commit();
        self.frame_pending = true;
        self.dirty = false;
    }

    /// Paint the whole keyboard at scale `f` (buffer pixels per surface unit).
    fn render_pixmap(&mut self, f: f32) -> Option<Pixmap> {
        self.layout_hits();
        let p = self.palette();
        let (pw, ph) = ((self.width as f32 * f).round() as i32, (self.height as f32 * f).round() as i32);
        let mut pixmap = Pixmap::new(pw as u32, ph as u32)?;

        let alpha = (self.config.opacity * 255.0) as u8;
        let bg = Rgba(p.bg.0, p.bg.1, p.bg.2, alpha);
        self.renderer.fill_round_rect(&mut pixmap, 0.0, 0.0, pw as f32, ph as f32, 12.0 * f, bg);

        // Size text from a main-row key, not the shorter function row.
        let unit_h = self.hits.iter().find(|h| h.4 == Target::Key(1, 0)).map_or(40.0, |h| h.3);
        let font_px = (unit_h * 0.42).clamp(9.0, 30.0) * f;
        let shift = self.shift_active();
        let caps = self.caps;
        let layout_name = self.keymap.as_ref().map(|km| km.layout_name()).unwrap_or_default();

        for &(x, y, w, h, target) in &self.hits.clone() {
            let (x, y, w, h) = (x * f, y * f, w * f, h * f);
            let hovered = self.hover == Some(target);
            let pressed = self.pressed == Some(target);
            let mut text_color = p.text;
            let mut small = false;
            let mut locked_outline = false;
            let (mut fill, label): (Rgba, String) = match target {
                Target::Key(r, i) => {
                    let key = self.rows[r][i];
                    match key.kind {
                        Kind::Gap => continue,
                        Kind::Char => {
                            let label = self
                                .keymap
                                .as_mut()
                                .and_then(|km| km.label(key.code, shift, caps))
                                .unwrap_or_default();
                            (p.key, label)
                        }
                        Kind::Space => {
                            small = true;
                            text_color = p.text_dim;
                            (p.key, layout_name.clone())
                        }
                        Kind::Special(label) => {
                            let label = if label == "⌫" && !self.renderer.has_glyph('⌫') { "Bksp" } else { label };
                            small = label.chars().count() > 1;
                            (p.key_special, label.to_string())
                        }
                        Kind::Modifier(label) => {
                            small = true;
                            locked_outline = self.mods.is_locked(key.code);
                            let active = self.mods.is_active(key.code);
                            if active {
                                text_color = p.on_accent;
                            }
                            let fill = if !active {
                                p.key_special
                            } else if layout::is_shift(key.code) {
                                p.accent
                            } else {
                                p.command
                            };
                            (fill, label.to_string())
                        }
                        Kind::Caps => {
                            small = true;
                            if caps {
                                text_color = p.on_accent;
                            }
                            (if caps { p.accent } else { p.key_special }, "Caps".to_string())
                        }
                    }
                }
                Target::Suggestion(i) => {
                    small = true;
                    (p.suggestion, self.suggestions.get(i).cloned().unwrap_or_default())
                }
                Target::Esc => {
                    small = true;
                    (p.key_special, "Esc".to_string())
                }
                Target::Move => (p.suggestion, "@move".to_string()),
                Target::Resize => (p.suggestion, "@resize".to_string()),
                Target::Hide => {
                    text_color = p.text_dim;
                    (p.suggestion, "×".to_string())
                }
            };
            let empty_suggestion = matches!(target, Target::Suggestion(_)) && label.is_empty();
            if pressed {
                fill = p.key_pressed;
            } else if hovered && !empty_suggestion {
                fill = p.key_hover;
            }
            self.renderer.fill_round_rect(&mut pixmap, x, y, w, h, 6.0 * f, fill);
            if locked_outline {
                // Locked modifier: a bright ring inside the key.
                let inset = 2.0 * f;
                self.renderer.stroke_round_rect(&mut pixmap, x + inset, y + inset, w - 2.0 * inset, h - 2.0 * inset, 5.0 * f, 2.0 * f, p.on_accent);
            }
            if hovered && !empty_suggestion {
                self.renderer.stroke_round_rect(&mut pixmap, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 6.0 * f, 1.0 * f, p.accent);
            }
            if self.draw_icon(&mut pixmap, &label, x, y, w, h, f) {
                continue;
            }
            if !label.is_empty() {
                let px = if small { font_px * 0.72 } else { font_px };
                self.renderer.text_centered(&mut pixmap, &label, x + w / 2.0, y + h / 2.0, w - 6.0 * f, px, text_color);
            }
        }
        Some(pixmap)
    }

    /// Vector icons for labels the UI font may not have. True if drawn.
    #[allow(clippy::too_many_arguments)]
    fn draw_icon(&self, pixmap: &mut Pixmap, label: &str, x: f32, y: f32, w: f32, h: f32, f: f32) -> bool {
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let r = (w.min(h) * 0.18).max(4.0 * f);
        let p = self.palette();
        let color = p.text;
        let dim = p.text_dim;
        match label {
            "↑" => self.renderer.fill_polygon(pixmap, &[(cx, cy - r), (cx + r, cy + r * 0.6), (cx - r, cy + r * 0.6)], color),
            "↓" => self.renderer.fill_polygon(pixmap, &[(cx, cy + r), (cx + r, cy - r * 0.6), (cx - r, cy - r * 0.6)], color),
            "←" => self.renderer.fill_polygon(pixmap, &[(cx - r, cy), (cx + r * 0.6, cy - r), (cx + r * 0.6, cy + r)], color),
            "→" => self.renderer.fill_polygon(pixmap, &[(cx + r, cy), (cx - r * 0.6, cy - r), (cx - r * 0.6, cy + r)], color),
            "@move" => {
                // 2x3 grip dots
                for dx in [-0.45, 0.45] {
                    for dy in [-0.9, 0.0, 0.9] {
                        let (px, py) = (cx + dx * r, cy + dy * r);
                        self.renderer.fill_round_rect(pixmap, px - 1.6 * f, py - 1.6 * f, 3.2 * f, 3.2 * f, 1.6 * f, dim);
                    }
                }
            }
            "@resize" => {
                // Two-headed diagonal arrow (top-left to bottom-right), matching
                // the resize cursor.
                let s = std::f32::consts::FRAC_1_SQRT_2;
                let (head_len, head_half) = (r * 0.75, r * 0.45);
                for sign in [-1.0f32, 1.0] {
                    let (dx, dy) = (sign * s, sign * s); // direction toward this tip
                    let tip = (cx + sign * r, cy + sign * r);
                    let base = (tip.0 - dx * head_len, tip.1 - dy * head_len);
                    let (px, py) = (-dy, dx); // perpendicular
                    self.renderer.fill_polygon(
                        pixmap,
                        &[tip, (base.0 + px * head_half, base.1 + py * head_half), (base.0 - px * head_half, base.1 - py * head_half)],
                        dim,
                    );
                }
                let inset = head_len * s * 0.9;
                self.renderer.line(pixmap, (cx - r + inset, cy - r + inset), (cx + r - inset, cy + r - inset), 1.6 * f, dim);
            }
            _ => return false,
        }
        true
    }

    // ------------------------------------------------------------ pointer

    fn on_press(&mut self, button: u32) {
        let Some(target) = self.hit(self.pointer_pos) else { return };
        self.pressed = Some(target);
        self.dirty = true;
        match target {
            Target::Key(r, i) => {
                let right = button == BTN_RIGHT;
                let kind = self.rows[r][i].kind;
                if right && !matches!(kind, Kind::Char) {
                    return;
                }
                self.perform_key(r, i, right);
                if !right && matches!(kind, Kind::Char | Kind::Space | Kind::Special(_)) {
                    self.start_repeat(r, i);
                }
            }
            Target::Suggestion(i) if button == BTN_LEFT => self.accept_suggestion(i),
            Target::Esc if button == BTN_LEFT => {
                self.uinput.tap(layout::KEY_ESC, &[]);
                self.end_word(false);
            }
            Target::Move if button == BTN_LEFT => {
                let mouse = self.last_relative.is_some_and(|t| t.elapsed() < Duration::from_millis(500));
                self.drag = Some(if mouse {
                    Drag::Move { offset: (0.0, 0.0), start_margin: self.margin }
                } else {
                    Drag::MoveAbsolute { grab: self.pointer_pos }
                });
            }
            Target::Resize => {
                // Free resize with a right-drag, or after tapping on-screen Shift
                // (the panel never has keyboard focus, so it can't see a physical Shift).
                let free = button == BTN_RIGHT || self.shift_active();
                self.clear_mods();
                self.drag = Some(Drag::Resize { start_local: self.pointer_pos, start_size: (self.width, self.height), free });
            }
            Target::Hide if button == BTN_LEFT => {
                self.pressed = None;
                self.hide();
            }
            _ => {}
        }
    }

    fn on_release(&mut self) {
        self.stop_repeat();
        if self.drag.take().is_some() {
            self.config.x = self.margin.0;
            self.config.y = self.margin.1;
            self.config.width = self.width;
            self.config.height = self.height;
            self.config.save();
        }
        self.pressed = None;
        self.dirty = true;
    }

    fn on_motion(&mut self) {
        if let Some(&Drag::Resize { start_local, start_size, free }) = self.drag.as_ref() {
            let dx = (self.pointer_pos.0 - start_local.0) as f32;
            let dy = (self.pointer_pos.1 - start_local.1) as f32;
            let (w, h) = if free {
                (
                    (start_size.0 as f32 + dx).max(MIN_W as f32),
                    (start_size.1 as f32 + dy).max(MIN_H as f32),
                )
            } else {
                let fr = self.config.function_row;
                // Nearest fixed-ratio size to where the pointer puts the corner.
                let target = (start_size.0 as f32 + dx, start_size.1 as f32 + dy);
                let mut w = layout::proportional_fit(target.0, target.1, fr);
                w = w.max(MIN_W as f32).max(layout::proportional_width(MIN_H as f32, fr));
                (w, layout::proportional_height(w, fr))
            };
            let (w, h) = (w.round() as u32, h.round() as u32);
            if (w, h) != (self.width, self.height)
                && let Some(layer) = &self.layer
            {
                layer.set_size(w, h);
                layer.commit();
            }
            return;
        }
        if let Some(&Drag::MoveAbsolute { grab }) = self.drag.as_ref() {
            // Positions are relative to where the surface was when KWin sent them,
            // so only trust them once the last margin change is confirmed.
            if !self.move_sync_pending {
                let x = self.margin.0 + (self.pointer_pos.0 - grab.0).round() as i32;
                let y = self.margin.1 + (self.pointer_pos.1 - grab.1).round() as i32;
                if self.set_position(x, y) {
                    self.conn.display().sync(&self.qh, MoveSync);
                    self.move_sync_pending = true;
                }
            }
            return;
        }
        if self.drag.is_some() {
            return;
        }
        let hover = self.hit(self.pointer_pos);
        if hover != self.hover {
            self.hover = hover;
            self.set_cursor(hover);
            self.dirty = true;
        }
    }

    fn on_relative_motion(&mut self, delta: (f64, f64)) {
        self.last_relative = Some(Instant::now());
        let Some(Drag::Move { offset, start_margin }) = self.drag.as_mut() else { return };
        offset.0 += delta.0;
        offset.1 += delta.1;
        let x = start_margin.0 + offset.0.round() as i32;
        let y = start_margin.1 + offset.1.round() as i32;
        self.set_position(x, y);
    }

    /// Moves the panel (clamped to the output); returns whether it moved.
    fn set_position(&mut self, mut x: i32, mut y: i32) -> bool {
        if let Some((ow, oh)) = self.output_size() {
            x = x.clamp(0, (ow - self.width as i32).max(0));
            y = y.clamp(0, (oh - self.height as i32).max(0));
        }
        if (x, y) == self.margin {
            return false;
        }
        self.margin = (x, y);
        if let Some(layer) = &self.layer {
            layer.set_margin(y, 0, 0, x);
            layer.commit();
        }
        true
    }
}

// ---------------------------------------------------------------- Wayland handlers

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, factor: i32) {
        if factor != self.scale {
            self.scale = factor;
            self.pool = None;
            self.dirty = true;
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        self.frame_pending = false;
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, output: &wl_output::WlOutput) {
        if self.layer.as_ref().is_some_and(|l| l.wl_surface() == surface) {
            self.panel_output = Some(output.clone());
            self.fit_to_output();
        }
    }
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, output: &wl_output::WlOutput) {
        if self.panel_output.as_ref() == Some(output) {
            self.panel_output = None;
        }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.fit_to_output();
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.fit_to_output();
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if self.panel_output.as_ref() == Some(&output) {
            self.panel_output = None;
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.drop_fractional();
        self.layer = None;
        self.panel_output = None;
        self.drag = None;
        self.pressed = None;
        self.hover = None;
        self.stop_repeat();
        self.pool = None;
        self.configured = false;
        self.frame_pending = false;
        self.update_tray();
        self.schedule_reshow();
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, configure: LayerSurfaceConfigure, _: u32) {
        if configure.new_size.0 > 0 {
            self.width = configure.new_size.0;
        }
        if configure.new_size.1 > 0 {
            self.height = configure.new_size.1;
        }
        if !self.configured {
            self.schedule_offscreen_check();
        }
        self.configured = true;
        self.frame_pending = false;
        self.dirty = true;
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            // Only used to receive the system keymap; this surface never takes focus.
            self.keyboard = self.seat_state.get_keyboard(qh, &seat, None).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none()
            && let Ok(pointer) = self.seat_state.get_pointer(qh, &seat)
        {
            self.cursor_device = self.cursor_shapes.as_ref().map(|m| m.get_shape_device(&pointer, qh));
            self.relative_pointer = self.relative_state.get_relative_pointer(&pointer, qh).ok();
            self.pointer = Some(pointer);
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, capability: Capability) {
        if capability == Capability::Keyboard
            && let Some(kb) = self.keyboard.take()
        {
            kb.release();
        }
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
            self.cursor_device = None;
            self.relative_pointer = None;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for App {
    fn enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32, _: &[u32], _: &[Keysym]) {}
    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: &wl_surface::WlSurface, _: u32) {}
    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}
    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}
    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, _: u32, _: KeyEvent) {}
    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
    fn update_keymap(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_keyboard::WlKeyboard, keymap: Keymap<'_>) {
        match SystemKeymap::from_string(keymap.as_string(), layout::common_codes()) {
            Some(mut km) => {
                km.set_group(self.group);
                self.keymap = Some(km);
                self.refresh_rows();
            }
            None => eprintln!("vboard: could not parse the system keymap"),
        }
        self.dirty = true;
    }
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        let Some(surface) = self.layer.as_ref().map(|l| l.wl_surface().clone()) else { return };
        for event in events {
            if event.surface != surface {
                continue;
            }
            self.pointer_pos = event.position;
            match event.kind {
                PointerEventKind::Enter { serial } => {
                    self.pointer_serial = serial;
                    self.on_motion();
                    self.set_cursor(self.hover);
                }
                PointerEventKind::Leave { .. } => {
                    if self.drag.is_none() {
                        self.hover = None;
                        self.dirty = true;
                    }
                }
                PointerEventKind::Motion { .. } => self.on_motion(),
                PointerEventKind::Press { button, .. } => self.on_press(button),
                PointerEventKind::Release { .. } => self.on_release(),
                PointerEventKind::Axis { .. } => {}
            }
        }
    }
}

impl RelativePointerHandler for App {
    fn relative_pointer_motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ZwpRelativePointerV1, _: &wl_pointer::WlPointer, event: RelativeMotionEvent) {
        self.on_relative_motion(event.delta);
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);
