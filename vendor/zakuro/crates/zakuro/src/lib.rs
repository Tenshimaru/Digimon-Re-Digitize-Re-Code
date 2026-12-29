//! Digimon Re:Digitize Re:Code window frontend, game library, in-game overlay menu,
//! and frame-paced execution loop

mod audio;
mod camera;
mod cli;
mod gamepad;
mod gui;
mod input;
mod library;
mod menus;
mod microphone;
mod present;
mod pro_controller;
mod recompile;
mod report;
mod settings;
mod setup_ui;
pub mod single_screen;
mod subtitles;
mod zig;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Fullscreen, Icon, Window, WindowId};

use zakuro_common::Screen;
use zakuro_core::{loader, Config, FrameOutcome, System};
use zakuro_gpu::{touch_viewport, GpuScreen, Overlay, PresentError, RendererKind, ScreenImage, SingleScreenSpec};

use gui::Gui;
use input::Keyboard;
use library::Library;
use menus::{Action, Menus};
use present::Backend;
use recompile::{Job, Stage, Toolchain, Wanted};
use settings::{
    ButtonPromptMode, CameraSource, DecodeTextLang, InputGlyphFamily, MicrophoneSource, Renderer, Screens, Settings,
};
use setup_ui::{SetupAction, SetupState};
use single_screen::{
    draw_single_screen_hud, HudOverlayAction, PadHudEvent, QuickTouchAction, SingleScreenController,
    SingleScreenMode,
};
use subtitles::SubtitleOverlay;

pub use zakuro_core::memory::Memory;
pub use zakuro_core::recompiled::Linked;
pub use zakuro_core::state::VERSION as STATE_VERSION;

use crate::settings::Orientation;

/// what a program built on Re:Code shows over its game, derived from guest memory,
/// a line kept in a corner and a notice shown for a moment
/// a recompiled game can show what the game keeps hidden this way (its alignment, a timer) w/o drawing into the game's own screens
pub trait GameOverlay {
    /// called after each frame the game runs, w/ its memory
    fn frame(&mut self, memory: &mut Memory) -> OverlayText;
}

/// what a GameOverlay shows after a frame
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct OverlayText {
    /// a line in the bottom right corner while it's some
    pub corner: Option<String>,
    /// a notice at the top for a moment, like a save state's
    pub notice: Option<String>,
}

/// runs the emulator like the command line says, on recompiled code linked into the program when there's some
pub fn run(linked: Option<Linked>) {
    run_with(linked, None)
}

/// runs the emulator like run does, w/ an overlay over the game
pub fn run_with(linked: Option<Linked>, overlay: Option<Box<dyn GameOverlay>>) {
    run_with_args(std::env::args().skip(1), linked, overlay);
}

/// runs the emulator from explicit CLI arguments (without argv[0]), w/ optional linked code and overlay
pub fn run_with_args<I, S>(args: I, linked: Option<Linked>, overlay: Option<Box<dyn GameOverlay>>)
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    run_with_save_root(args, linked, overlay, None);
}

/// The launcher may keep player progress separate from replaceable game assets.
pub fn run_with_save_root<I, S>(
    args: I,
    linked: Option<Linked>,
    overlay: Option<Box<dyn GameOverlay>>,
    save_root: Option<PathBuf>,
)
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    report::init();

    let options = match cli::parse_from(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{}: {message}", window_prefix().to_ascii_lowercase());
            std::process::exit(2);
        }
    };
    if let Some(dump_path) = &options.dump_setup_ui {
        let rom_opt = options.rom.as_deref().map(Path::new);
        if let Err(err) = setup_ui::render_setup_ui_to_png(Path::new(dump_path), rom_opt) {
            eprintln!("{}: --dump-setup-ui failed: {err}", window_prefix());
            std::process::exit(1);
        }
        println!("{}: rendered setup UI -> {dump_path}", window_prefix());
        return;
    }

    let mut settings = Settings::load();
    // the console's own number, made the first time and kept, it tells this one apart from others over local wireless
    if settings.console_id == 0 {
        use std::hash::{BuildHasher, Hasher};
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_nanos()));
        settings.console_id = hasher.finish() | 1;
        settings.save();
    }

    let data_dir = options.data.clone().map(PathBuf::from).or_else(default_data_dir);
    if let Some(dir) = &data_dir {
        report::to_file(dir);
        if save_root.is_none() && options.data.is_none() {
            bring_saves(dir);
        }
    }
    let save_root = save_root.or_else(|| data_dir.clone());
    if let Some(root) = &save_root {
        log::info!("Player data directory: {}", root.display());
    }

    let mut active = settings.clone();
    if let Some(layout) = options.layout {
        active.layout = layout;
    }
    let env_hud = std::env::var("DECODE_SINGLE_SCREEN_MODE")
        .ok()
        .and_then(|v| SingleScreenMode::parse(&v));
    let startup_hud = options.hud.or(env_hud);
    if let Some(hud) = startup_hud {
        active.single_screen_mode = hud;
    }
    if let Some(top_shape) = options.widescreen {
        active.top_shape = top_shape;
    }
    if let Some(fps) = options.fps {
        active.decode_fps_60 = fps == 60;
        settings.decode_fps_60 = active.decode_fps_60;
    }
    if options.no_subtitles {
        active.cutscene_subtitles = false;
    }
    if let Some(bp) = options.button_prompts {
        active.button_prompts = bp;
    }
    if let Ok(res_str) = std::env::var("DECODE_RESOLUTION") {
        if let Ok(res) = res_str.trim().parse::<u32>() {
            let clamped = res.clamp(1, 8);
            settings.resolution = clamped;
            active.resolution = clamped;
        }
    }
    if let Ok(vol_str) = std::env::var("DECODE_VOLUME") {
        if let Ok(vol) = vol_str.trim().parse::<f32>() {
            let clamped = vol.clamp(0.0, 1.0);
            settings.volume = clamped;
            active.volume = clamped;
        }
    }
    if env_truthy_local("DECODE_MUTE") {
        settings.mute = true;
        active.mute = true;
    }
    if let Ok(tamer) = std::env::var("DECODE_TAMER_NAME") {
        let trimmed = tamer.trim();
        if !trimmed.is_empty() {
            settings.nickname = trimmed.to_owned();
            active.nickname = trimmed.to_owned();
        }
    }
    let startup_qr = options
        .qr
        .clone()
        .or_else(|| std::env::var("DECODE_QR_IMAGE").ok())
        .map(|s| PathBuf::from(s.trim()))
        .filter(|p| !p.as_os_str().is_empty() && p.is_file());
    if let Some(qr_path) = startup_qr {
        set_env_live("DECODE_QR_IMAGE", &qr_path.to_string_lossy());
        settings.camera = CameraSource::Picture;
        settings.camera_picture = Some(qr_path.clone());
        active.camera = CameraSource::Picture;
        active.camera_picture = Some(qr_path);
    }
    let auto_room_rx = if options.headless.is_none() && !env_truthy_local("DECODE_VANILLA") {
        let room_target = options.room.clone().or_else(|| {
            if zakuro_core::services::soc::online_enabled() {
                std::env::var("DECODE_ROOM_HOST")
                    .or_else(|_| std::env::var("DECODE_COLOSSEUM_HOST"))
                    .ok()
            } else {
                None
            }
        });
        if let Some(addr) = room_target
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("off") && !s.eq_ignore_ascii_case("none"))
        {
            let nick: String = match settings.nickname.trim() {
                "" => "Player".into(),
                n => n.chars().take(10).collect(),
            };
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = std::thread::Builder::new().name("colosseum-room".into()).spawn(move || {
                let _ = tx.send(zakuro_core::room::Connection::join(&addr, &nick, ""));
            });
            Some(rx)
        } else {
            None
        }
    } else {
        None
    };
    if let Some(dir) = &options.dump_textures {
        set_env_live("DECODE_DUMP_TEXTURES", dir);
        set_env_live("ZAKURO_DUMP_TEXTURES", dir);
        active.dump_textures = true;
    }
    if let Some(scale) = options.dump_textures_scale {
        let s = scale.to_string();
        set_env_live("DECODE_DUMP_SCALE", &s);
        set_env_live("ZAKURO_DUMP_SCALE", &s);
        active.dump_textures_scale = scale.clamp(1, 8);
    }
    if let Some(hashes) = &options.texture_hashes {
        set_env_live("DECODE_TEXTURE_HASHES", hashes);
        set_env_live("ZAKURO_TEXTURE_HASHES", hashes);
    }
    sync_dump_textures_runtime(
        &active,
        options.dump_textures.as_deref(),
        data_dir.as_deref(),
        Some(single_screen::DECODE_PROGRAM_ID),
    );
    let gamepads = gamepad::Gamepads::new(settings.pad.clone());
    let detected_input_family = std::env::var("DECODE_INPUT_GLYPHS")
        .ok()
        .and_then(|v| ButtonPromptMode::parse(&v))
        .and_then(|m| (m != ButtonPromptMode::Auto).then(|| m.resolve(InputGlyphFamily::KeyboardMouse)))
        .or_else(|| gamepads.last_family())
        .unwrap_or(InputGlyphFamily::KeyboardMouse);
    if let Some(env_lang) = std::env::var("DECODE_LANG")
        .ok()
        .and_then(|v| DecodeTextLang::parse(&v))
    {
        active.decode_lang = env_lang;
        settings.decode_lang = env_lang;
    }
    sync_widescreen_env(active.top_shape);
    sync_decode_runtime_env(&active, detected_input_family, data_dir.as_deref());
    let subtitles = SubtitleOverlay::new(data_dir.as_deref());
    let setup_open = options.setup;

    let mut app = App {
        keyboard: Keyboard::new(settings.keys.clone()),
        gamepads,
        detected_input_family,
        scale: options.scale.unwrap_or(active.scale).max(1),
        layout: active.layout,
        orientation: active.orientation,
        top_shape: active.top_shape,
        startup_layout: options.layout,
        startup_hud,
        startup_widescreen: options.widescreen,
        single_screen: SingleScreenController::default(),
        quick_swap_return_layout: None,
        options,
        active,
        settings,
        linked,
        overlay,
        overlay_corner: None,
        library: Library::new(data_dir.clone()),
        subtitles,
        setup_open,
        setup: SetupState::default(),
        save_root,
        data_dir,
        game: None,
        menus: {
            let mut menus = Menus::default();
            menus.slot = 1;
            menus
        },
        jobs: Vec::new(),
        waiting: Vec::new(),
        download_compiler: false,
        gui: None,
        backend: None,
        window: None,
        audio: None,
        mouse_down: false,
        tilting_from: None,
        mouse_camera_enabled: mouse_camera_enabled_from_env(),
        mouse_sens: mouse_sensitivity_from_env(),
        right_mouse_dragging: false,
        mouse_locked: false,
        mouse_delta: (0.0, 0.0),
        mouse_c_stick: (0.0, 0.0),
        cursor: (0.0, 0.0),
        last_title_update: Instant::now(),
        next_frame: Instant::now(),
        skipped: 0,
        shown: 0,
        spent: Spent::default(),
        paused: false,
        fast_forward_key: false,
        fast_forwarding: false,
        focused: true,
        next_shown: Instant::now(),
        stop: false,
        camera: None,
        microphone: None,
        blowing: std::sync::Arc::default(),
        room_server: None,
        room: None,
        auto_room_rx,
        dlp_guest: None,
        dlp_own: None,
        wireless_reboot: None,
        maximized_before_full_screen: false,
        resize_after_full_screen: false,
    };

    if let Some(frames) = app.options.headless {
        app.start();
        if let Some(game) = &mut app.game {
            run_headless(&mut game.system, frames);
            if let Some(file) = app.options.state_save.clone() {
                // written beside it first, so a state cut short never replaces a whole one
                let partial = PathBuf::from(format!("{file}.new"));
                let saved = game.system.save_state().and_then(|bytes| {
                    std::fs::write(&partial, &bytes).and_then(|()| std::fs::rename(&partial, &file)).map_err(|error| error.to_string())
                });
                match saved {
                    Ok(()) => println!("{}: state saved", window_prefix()),
                    Err(error) => {
                        eprintln!("{}: state not saved, {error}", window_prefix());
                        std::process::exit(3);
                    }
                }
            }
        }
        return;
    }

    if let Some(folder) = app.settings.games.clone() {
        app.library.scan(&folder);
    }
    app.audio = if app.options.mute {
        None
    } else {
        audio::Audio::open(zakuro_core::AUDIO_SAMPLE_RATE).inspect_err(|error| log::warn!("no sound, {error}")).ok()
    };
    app.apply_volume();

    let event_loop = EventLoop::new().expect("create an event loop");
    event_loop.set_control_flow(ControlFlow::Poll);
    if let Err(error) = event_loop.run_app(&mut app) {
        eprintln!("{}: {error}", window_prefix());
    }
}

/// opens a folder in the system's file manager
fn show_folder(folder: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    match std::process::Command::new(program).arg(folder).spawn() {
        // waited for so it leaves nothing behind when it closes (no zombies here)
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(error) => log::warn!("showing {}: {error}", folder.display()),
    }
}

/// the system's place for Re:Code user data (falling back to any existing legacy data folder)
fn default_data_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share")))
    }?;
    let preferred = dir.join("Digimon Re-Digitize Re-Code");
    if preferred.exists() {
        return Some(preferred);
    }
    let legacy_decode = dir.join("DecodeNative");
    if legacy_decode.exists() {
        return Some(legacy_decode);
    }
    let legacy_dir: String = [122u8, 97, 107, 117, 114, 111].into_iter().map(char::from).collect();
    let legacy = dir.join(legacy_dir);
    if legacy.exists() {
        return Some(legacy);
    }
    Some(preferred)
}

/// how long ago a state was saved, like a person would say it
fn ago(time: std::time::SystemTime) -> String {
    let seconds = time.elapsed().map_or(0, |elapsed| elapsed.as_secs());
    match seconds {
        0..60 => "saved just now".into(),
        60..120 => "saved a minute ago".into(),
        120..3600 => format!("saved {} minutes ago", seconds / 60),
        3600..7200 => "saved an hour ago".into(),
        7200..86400 => format!("saved {} hours ago", seconds / 3600),
        86400..172800 => "saved yesterday".into(),
        _ => format!("saved {} days ago", seconds / 86400),
    }
}

/// copies any legacy ./user directory saves into the configured data directory on first run
fn bring_saves(data: &Path) {
    let (old, new) = (Path::new("user"), data.join("user"));
    if new.exists() || !old.is_dir() {
        return;
    }
    // a copy cut short is left under another name, and tried again
    let partial = data.join("user.copying");
    let copied = std::fs::remove_dir_all(&partial)
        .or_else(|error| if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
        .and_then(|()| copy_dir(old, &partial))
        .and_then(|()| std::fs::rename(&partial, &new));
    match copied {
        Ok(()) => log::info!("copied the saves in ./user to {}, the old ones stay as they were", new.display()),
        Err(error) => log::warn!("could not copy the saves in ./user to {}, {error}", new.display()),
    }
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// builds a System w/ no title loaded and both screens filled w/ a solid color,
/// to check the presentation path (framebuffer config => guest memory => window) apart from any title's boot
/// logic, and that the GPU starts, a packed release gets tried w/ it
fn paint_test_pattern(config: Config) -> System {
    use zakuro_core::memory::{MemoryRegion, MemoryState, Permission};

    let mut system = System::new(config);
    if system.config.hardware_renderer {
        match system.gpu.enable_hardware_renderer(system.config.resolution, system.config.device.clone(), None) {
            Ok(name) => log::info!("the 3D draws on {name}"),
            Err(error) => log::warn!("the 3D can't draw on the GPU, {error}"),
        }
    }

    // ABGR in memory for format 0 (Rgba8), red = 00 00 00 FF?
    let paint = |system: &mut System, screen: Screen, rgba: [u8; 4]| {
        let width = screen.width();
        let height = screen.height();
        let stride = height * 4;
        let size = stride * width;

        let block = system
            .memory
            .phys
            .allocate(MemoryRegion::Base, size)
            .expect("allocate test pattern framebuffer");

        let vaddr = zakuro_core::services::gsp::physical_to_virtual(system, block.addr);
        system.memory.map(
            vaddr,
            block.addr,
            size,
            Permission::READ | Permission::WRITE,
            MemoryState::Shared,
        );

        let mut pixel = [0u8; 4];
        pixel[3] = rgba[0]; // r
        pixel[2] = rgba[1]; // g
        pixel[1] = rgba[2]; // b
        pixel[0] = rgba[3]; // a
        let mut data = Vec::with_capacity(size as usize);
        for _ in 0..(size / 4) {
            data.extend_from_slice(&pixel);
        }
        system.memory.write_physical(block.addr, &data);

        let index = match screen {
            Screen::Top => 0,
            Screen::Bottom => 1,
        };
        system.set_framebuffer(index, 0, block.addr, block.addr, stride, 0);
    };

    paint(&mut system, Screen::Top, [220, 40, 40, 255]); // red
    paint(&mut system, Screen::Bottom, [40, 90, 220, 255]); // blue
    system
}

fn run_headless(system: &mut System, frames: u64) {
    let start = Instant::now();
    let mut outcome = FrameOutcome::Completed;
    let mut ran = 0;
    for _ in 0..frames {
        outcome = system.run_frame();
        ran += 1;
        if outcome != FrameOutcome::Completed {
            break;
        }
    }
    let elapsed = start.elapsed();
    println!("{outcome:?} after {ran} frames in {elapsed:.2?}");
    println!(
        "{:.1} MIPS, {}",
        system.cpu.cycles as f64 / elapsed.as_secs_f64() / 1e6,
        system.status_line()
    );
    if !system.fatal_errors.is_empty() {
        println!("fatal errors: {}", system.fatal_errors.join("; "));
    }
    for (thread, pc, hits) in system.hot_spots(10) {
        println!("  hot {thread:<8} 0x{pc:08X} {hits}");
    }
}

/// a game being played
struct Running {
    system: System,
    path: PathBuf,
    name: String,
    /// recorded input stream (DECODE_RECORD=file) for deterministic playback
    recorder: Option<zakuro_core::replay::Recorder>,
    /// input recording loaded for deterministic playback (DECODE_REPLAY=file)
    /// played back in place of the keyboard's and the controllers', and the frames run
    replay: Option<zakuro_core::replay::Replay>,
    frame: u64,
    /// frames run since counting_since, for the frame rate
    frames: u32,
    counting_since: Instant,
    fps: f32,
}

impl Running {
    fn new(system: System, path: PathBuf, name: String) -> Running {
        Running {
            system,
            path,
            name,
            recorder: None,
            replay: None,
            frame: 0,
            frames: 0,
            counting_since: Instant::now(),
            fps: 0.0,
        }
    }

    fn count_frame(&mut self) {
        self.frames += 1;
        let elapsed = self.counting_since.elapsed();
        if elapsed >= Duration::from_millis(500) {
            self.fps = self.frames as f32 / elapsed.as_secs_f32();
            self.frames = 0;
            self.counting_since = Instant::now();
        }
    }
}

struct App {
    options: cli::Options,
    /// the settings as the user left them, those get saved
    settings: Settings,
    /// the settings in force, what the running game has of its own over the general ones, which is all there is w/o a game
    active: Settings,
    linked: Option<Linked>,
    /// optional HUD overlay and corner status text over the active game
    overlay: Option<Box<dyn GameOverlay>>,
    overlay_corner: Option<String>,
    data_dir: Option<PathBuf>,
    save_root: Option<PathBuf>,
    game: Option<Running>,
    library: Library,
    subtitles: SubtitleOverlay,
    setup_open: bool,
    setup: SetupState,
    menus: Menus,
    jobs: Vec<Job>,
    /// the games waiting for their turn to recompile, the next one first
    waiting: Vec<Wanted>,
    /// the player said yes to downloading a compiler for the next recompile
    download_compiler: bool,
    gui: Option<Gui>,
    // backend must be declared (and so dropped) b4 window, Rust drops struct fields in declaration order,
    // and the GL surface's Drop calls eglDestroySurface,
    // which on Wayland does a protocol round trip against the window's wl_surface
    backend: Option<Backend>,
    window: Option<Window>,
    keyboard: Keyboard,
    gamepads: gamepad::Gamepads,
    detected_input_family: InputGlyphFamily,
    audio: Option<audio::Audio>,
    /// the window's size, times the console's
    scale: u32,
    /// how the screens are arranged
    layout: Screens,
    orientation: Orientation,
    /// how wide the top screen shows
    top_shape: settings::TopShape,
    /// startup CLI overrides applied before manual layout/widescreen adjustments
    startup_layout: Option<Screens>,
    startup_hud: Option<SingleScreenMode>,
    startup_widescreen: Option<settings::TopShape>,
    /// adaptive single-screen state detector & synthetic touch pulse controller
    single_screen: SingleScreenController,
    /// previous layout saved when F8 temporarily switches to BottomOnly
    quick_swap_return_layout: Option<Screens>,
    /// the left button is down, and where the pointer is, in window pixels
    mouse_down: bool,
    /// where the pointer was when the right button went down, it tilts the console while held
    tilting_from: Option<(f32, f32)>,
    /// PC mouse-look camera state (right-click drag or F2 cursor lock -> C-stick)
    mouse_camera_enabled: bool,
    mouse_sens: f32,
    right_mouse_dragging: bool,
    mouse_locked: bool,
    mouse_delta: (f32, f32),
    mouse_c_stick: (f32, f32),
    cursor: (f32, f32),
    last_title_update: Instant,
    /// when the next frame is due
    /// frames run to a schedule instead of one after another,
    /// so a slow one gets made up by the ones after it and the sound (made as the console runs) keeps up
    next_frame: Instant,
    /// frames in a row not shown while catching up
    skipped: u32,
    /// frames shown since the title was last updated
    shown: u32,
    /// how long emulating and showing frames took since the title was last updated, for the frame rate's log
    spent: Spent,
    /// stopped w/ F1, w/o the menu
    paused: bool,
    /// Tab is held down, for fast forward
    fast_forward_key: bool,
    /// whether the window is in front, for --focus-pad
    focused: bool,
    /// the game runs as fast as it can, its sound left out
    fast_forwarding: bool,
    /// when fast forward shows its next frame, on a grid at the console's frame rate
    next_shown: Instant,
    stop: bool,
    /// what the running game's cameras were given to see, to give them another only when the settings change it
    camera: Option<(CameraSource, Option<PathBuf>)>,
    /// what the running game's mic was given to hear, same way
    microphone: Option<MicrophoneSource>,
    /// set while the blowing key is held, the mic hears it
    blowing: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// the room this program holds open, and the one it's in
    room_server: Option<zakuro_core::room::Server>,
    room: Option<zakuro_core::room::Connection>,
    auto_room_rx: Option<std::sync::mpsc::Receiver<Result<zakuro_core::room::Connection, String>>>,
    /// Download Play as a guest, while in a room w/ no game running
    dlp_guest: Option<zakuro_core::download_play::Guest>,
    /// the player's own copy of the child joined for, played instead of one sent
    dlp_own: Option<PathBuf>,
    /// the network the next game joins as it starts, the host's of a Download Play child
    wireless_reboot: Option<[u8; 16]>,
    /// the window was maximized when it went full screen, leaving full screen brings that back
    maximized_before_full_screen: bool,
    /// the layout or the scale changed while the window was full screen, which kept its size,
    /// so leaving full screen fits the window to them
    resize_after_full_screen: bool,
}

/// how long each step of the loop took, its mean and its longest
#[derive(Default)]
struct Spent {
    emulating: Times,
    showing: Times,
}

#[derive(Default)]
struct Times {
    total: Duration,
    longest: Duration,
    count: u32,
}

impl Times {
    fn add(&mut self, time: Duration) {
        self.total += time;
        self.longest = self.longest.max(time);
        self.count += 1;
    }
}

impl std::fmt::Display for Times {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mean = self.total.as_secs_f64() * 1e3 / self.count.max(1) as f64;
        write!(f, "{mean:.1} ms, at most {:.1}", self.longest.as_secs_f64() * 1e3)
    }
}

/// one 3DS frame, about 16.71 ms
const FRAME_TIME: Duration =
    Duration::from_nanos(zakuro_core::CYCLES_PER_FRAME * 1_000_000_000 / zakuro_core::kernel::thread::CPU_CLOCK_HZ);
/// how far behind the schedule may fall b4 it starts over instead of running fast to catch up, after a pause say
const CATCH_UP_LIMIT: Duration = Duration::from_millis(200);
/// frames that may go unshown in a row while catching up
const MAX_SKIPPED: u32 = 4;

/// does a frame go unshown, the game running behind the schedule w/ a presenter that waits for the display,
/// and fewer than MAX_SKIPPED unshown b4 it
fn skips_showing(playing: bool, behind: bool, waits: bool, skipped: u32) -> bool {
    playing && behind && waits && skipped < MAX_SKIPPED
}

/// what the player is told when the 3D can't be drawn on the GPU
const GPU_FALLBACK: &str = "The 3D can't be drawn on the GPU, as Vulkan isn't working on this computer, so it's drawn in software. \
Games run much slower that way, and texture packs are left out. Updating the graphics driver usually fixes it; the log says \
what went wrong. To draw in software without this message, turn off \"Draw the 3D on the GPU\" in Settings, Graphics.";

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let size = self.window_size();
        let mut attributes = Window::default_attributes().with_title(window_prefix()).with_inner_size(size);
        if let Some(icon) = self.load_rom_window_icon() {
            attributes = attributes.with_window_icon(Some(icon));
        }
        if let Some((x, y)) = self.options.at {
            attributes = attributes.with_position(winit::dpi::PhysicalPosition::new(x, y));
        }
        let renderer = self.options.renderer.unwrap_or(match self.settings.renderer {
            Renderer::Vulkan => RendererKind::Vulkan,
            Renderer::OpenGl => RendererKind::OpenGl,
        });

        let backend = Backend::create(event_loop, attributes.clone(), renderer).or_else(|error| {
            if renderer != RendererKind::Vulkan {
                return Err(error);
            }
            // a machine w/o a working Vulkan driver still gets a window
            log::warn!("could not start the Vulkan backend, {error}, presenting with OpenGL instead");
            Backend::create(event_loop, attributes, RendererKind::OpenGl)
        });
        match backend {
            Ok((window, mut backend)) => {
                log::info!("presenting with the {} backend", backend.name());
                backend.set_layout(self.layout.screens());
                backend.set_orientation(self.orientation.screen_orientation());
                backend.set_top_width(self.active.top_shape.width());
                backend.set_scaling(self.active.filter.screens(), self.active.integer_scale);
                backend.set_stereo(self.active.stereo());
                backend.set_single_screen(self.current_single_screen_spec());
                self.gui = Some(Gui::new(&window));
                self.window = Some(window);
                self.backend = Some(backend);
                if self.options.fullscreen {
                    self.toggle_fullscreen();
                }
                // the game the command line names starts on the device the presenter may lend the renderer, once there's one
                self.start();
                self.update_window_title();
            }
            Err(error) => {
                eprintln!("{}: could not start the {renderer:?} backend: {error}", window_prefix());
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // Tab is fast forward while a game runs, not a key for moving the UI's focus around
        let (tab, repeat) = match &event {
            WindowEvent::KeyboardInput { event, .. } => (event.physical_key == PhysicalKey::Code(KeyCode::Tab), event.repeat),
            _ => (false, false),
        };
        let in_game = self.game.as_ref().is_some_and(|game| game.system.keyboard_request().is_none())
            && !self.menus.over_game();
        // a Tab held down keeps repeating over a message too
        let withheld = tab && (in_game || (repeat && self.game.is_some()));
        let consumed = match (&mut self.gui, &self.window) {
            (Some(gui), Some(window)) if !withheld => gui.event(window, &event),
            _ => false,
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            // keys let go while another window has the keyboard never come
            WindowEvent::Focused(true) => self.focused = true,
            WindowEvent::Focused(false) => {
                self.focused = false;
                self.fast_forward_key = false;
                self.right_mouse_dragging = false;
                self.mouse_delta = (0.0, 0.0);
                if self.mouse_locked {
                    self.set_mouse_lock(false, false);
                }
                self.blow(false);
                self.keyboard.release();
            }
            WindowEvent::Resized(size) => {
                if let Some(backend) = &mut self.backend {
                    backend.resize(size.width, size.height);
                }
            }
            WindowEvent::HoveredFile(_) => {
                self.setup.dragging_hover = true;
            }
            WindowEvent::HoveredFileCancelled => {
                self.setup.dragging_hover = false;
            }
            WindowEvent::DroppedFile(path) => {
                self.setup.dragging_hover = false;
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let is_rom = matches!(ext.as_str(), "3ds" | "cci" | "cxi" | "cia");
                let is_image = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp");
                if is_image && self.game.is_some() && !self.setup_open {
                    set_env_live("DECODE_QR_IMAGE", &path.to_string_lossy());
                    self.settings.camera = CameraSource::Picture;
                    self.settings.camera_picture = Some(path.clone());
                    self.active.camera = CameraSource::Picture;
                    self.active.camera_picture = Some(path.clone());
                    self.camera = None;
                    self.apply_camera();
                    let fname = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("QR image");
                    self.menus.toast = Some((format!("QR camera image loaded: {fname}"), Instant::now()));
                } else if is_rom {
                    self.setup_open = true;
                    self.game = None;
                    self.setup.validate_and_select_rom(path);
                } else {
                    self.setup_open = true;
                    self.setup.add_mod_or_patch(path);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(event, consumed),
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Left && !self.mouse_locked {
                    self.mouse_down = state == ElementState::Pressed && !self.pointer_taken(consumed);
                    self.touch();
                }
                if button == MouseButton::Right {
                    let pressed = state == ElementState::Pressed && !self.pointer_taken(consumed);
                    if self.mouse_camera_enabled {
                        self.right_mouse_dragging = pressed;
                        if !pressed {
                            self.mouse_delta = (0.0, 0.0);
                        }
                    } else {
                        self.tilting_from = pressed.then_some(self.cursor);
                        self.tilt();
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let next_cursor = (position.x as f32, position.y as f32);
                if self.mouse_camera_enabled && self.right_mouse_dragging && !self.mouse_locked {
                    let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor() as f32).max(1.0);
                    self.mouse_delta.0 += (next_cursor.0 - self.cursor.0) / scale;
                    self.mouse_delta.1 += (next_cursor.1 - self.cursor.1) / scale;
                }
                self.cursor = next_cursor;
                if !self.mouse_locked {
                    self.touch();
                }
                if !self.mouse_camera_enabled {
                    self.tilt();
                }
            }
            WindowEvent::RedrawRequested => self.step(event_loop),
            _ => {}
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _device_id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            if self.mouse_camera_enabled
                && self.mouse_locked
                && self.focused
                && self.game.is_some()
                && !self.menus.over_game()
            {
                self.mouse_delta.0 += dx as f32;
                self.mouse_delta.1 += dy as f32;
            }
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl App {
    /// the id of the running game, none w/o one or w/ the test pattern
    fn program_id(&self) -> Option<u64> {
        Some(self.game.as_ref()?.system.title.as_ref()?.program_id())
    }

    /// the console's settings for a game, from the command line and the settings it plays w/
    fn config(&self, settings: &Settings) -> Config {
        let interpret = self.options.interpreter || !settings.recompiled;
        Config {
            new3ds: self.options.new3ds,
            data_dir: self.data_dir.clone(),
            save_root: self.save_root.clone(),
            language: settings.language.code(),
            recompiled: self.options.recompiled.clone().filter(|_| !interpret).map(Into::into),
            linked: self.linked.filter(|_| !interpret),
            find_recompiled: !interpret,
            hardware_renderer: self.options.hardware_rasterizer.unwrap_or(settings.hardware_rasterizer),
            texture_packs: settings.texture_packs,
            interpolate: settings.frame_interpolation,
            enhancements: settings
                .enhancements
                .iter()
                .filter_map(|(id, names)| Some((u64::from_str_radix(id, 16).ok()?, names.clone())))
                .collect(),
            resolution: settings.resolution,
            device: self.backend.as_ref().and_then(Backend::shared_device),
            username: self.nickname(),
            console_id: settings.console_id,
            slider_3d: settings.slider_3d(),
            ..Config::default()
        }
    }

    /// starts what the command line asks for, the test pattern or a game
    fn start(&mut self) {
        if self.options.test_pattern {
            // the test pattern has no CPU program to run, paused keeps just presenting what's there
            let system = paint_test_pattern(self.config(&self.settings));
            self.game = Some(Running::new(system, PathBuf::new(), "test pattern".to_owned()));
            self.paused = true;
        } else if let Some(rom) = self.options.rom.clone() {
            if let Err(error) = self.play(Path::new(&rom)) {
                eprintln!("{}: {error}", window_prefix());
                std::process::exit(1);
            }
            if let (Some(file), Some(game)) = (self.options.state_load.clone(), &mut self.game) {
                // a state that doesn't load leaves the game booting as usual
                match std::fs::read(&file).map_err(|error| error.to_string()).and_then(|bytes| game.system.load_state(&bytes)) {
                    Ok(()) => println!("{}: state loaded", window_prefix()),
                    Err(error) => println!("{}: state not loaded, {error}", window_prefix()),
                }
            }
        }
        if self.options.profile {
            if let Some(game) = &mut self.game {
                game.system.enable_profiler();
            }
        }
    }

    /// starts the game at path in place of any other, w/ what it has of its own in the settings
    fn play(&mut self, path: &Path) -> Result<(), String> {
        // the old game and what it holds on the GPU go first, its sound too, and the overlay's line about it
        self.game = None;
        self.overlay_corner = None;
        if let Some(audio) = &self.audio {
            audio.clear();
        }
        // a Download Play guest goes with the game
        self.dlp_guest = None;
        // one from the command line isn't in the library (or not yet),
        // and a Download Play child listed apart from its game is there w/ no id
        let known = self.library.games.iter().find(|game| game.path == path && game.problem.is_none()).map(|game| game.program_id);
        let program_id = known.or_else(|| Some(zakuro_fs::Title::load(path).ok()?.program_id()));
        self.active = self.settings.for_game(program_id);
        if let Some(layout) = self.startup_layout {
            self.active.layout = layout;
        }
        if let Some(hud) = self.startup_hud {
            self.active.single_screen_mode = hud;
        }
        if let Some(top_shape) = self.startup_widescreen {
            self.active.top_shape = top_shape;
        }
        self.single_screen.reset();
        self.quick_swap_return_layout = None;
        sync_widescreen_env(self.active.top_shape);
        sync_dump_textures_runtime(
            &self.active,
            self.options.dump_textures.as_deref(),
            self.data_dir.as_deref(),
            program_id.or(Some(single_screen::DECODE_PROGRAM_ID)),
        );
        let started = self.start_game(path);
        if started.is_err() {
            self.active = self.settings.clone();
        }
        self.apply_layout();
        self.update_window_title();
        started
    }

    /// loads the game at path, the settings in force are for it
    fn start_game(&mut self, path: &Path) -> Result<(), String> {
        let mut config = self.config(&self.active);
        config.wireless_reboot = self.wireless_reboot.take();
        // the update, DLC and Download Play child found w/ the game in the library
        if let Some(game) = self.library.games.iter().find(|game| game.path == path) {
            config.update = game.update.as_ref().map(|update| update.path.clone());
            config.dlc = game.dlc.iter().map(|dlc| dlc.path.clone()).collect();
            config.dlp_child = game.dlp_child.as_ref().map(|child| child.path.clone());
        } else if let Some((update, dlc, dlp_child)) = library::addons_beside(path) {
            // one from the command line starts b4 the library's scan is in, or isn't in its folder, what's next to it goes w/ it
            config.update = update.map(|update| update.path);
            config.dlc = dlc.into_iter().map(|dlc| dlc.path).collect();
            config.dlp_child = dlp_child.map(|child| child.path);
        }
        // a recording starts the clock at a known time, for playing it back
        let legacy_rec_key: String = [90u8, 65, 75, 85, 82, 79, 95, 82, 69, 67, 79, 82, 68].into_iter().map(char::from).collect();
        let legacy_rep_key: String = [90u8, 65, 75, 85, 82, 79, 95, 82, 69, 80, 76, 65, 89].into_iter().map(char::from).collect();
        let record = std::env::var_os("DECODE_RECORD")
            .or_else(|| std::env::var_os(&legacy_rec_key))
            .map(PathBuf::from);
        let clock = zakuro_core::memory::config::host_clock();
        if record.is_some() {
            config.clock = Some(clock);
        }
        // and plays back from the clock it was made at
        let replay = match std::env::var_os("DECODE_REPLAY")
            .or_else(|| std::env::var_os(&legacy_rep_key))
            .map(PathBuf::from)
        {
            Some(file) => {
                let replay = zakuro_core::replay::Replay::open(&file).map_err(|error| format!("could not read {}, {error}", file.display()))?;
                log::info!("playing back the inputs in {}", file.display());
                config.clock = Some(replay.clock());
                Some(replay)
            }
            None => None,
        };
        let system = loader::load(path, config).map_err(|error| format!("could not open {}, {error}", path.display()))?;
        let outdated = system.recompiled.as_ref().is_some_and(|code| code.outdated());
        // the settings ask for the 3D on the GPU but Vulkan didn't start, only the log said so while the game ran slow
        let in_software = system.config.hardware_renderer && !system.gpu.draws_on_gpu();
        let name = self
            .library
            .games
            .iter()
            .find(|game| game.path == path)
            .map(|game| game.name.clone())
            .or_else(|| Some(library::Smdh::parse(system.title.as_ref()?.exefs_file("icon")?)?.name).filter(|name| !name.is_empty()))
            .or_else(|| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let mut game = Running::new(system, path.to_owned(), name);
        game.replay = replay;
        if let Some(record) = record {
            match zakuro_core::replay::Recorder::create(&record, clock) {
                Ok(recorder) => {
                    log::info!("recording the inputs to {}", record.display());
                    game.recorder = Some(recorder);
                }
                Err(error) => log::warn!("could not record to {}, {error}", record.display()),
            }
        }
        // both can be true, and the GPU's is what explains a slow game
        let notes: Vec<String> = [
            in_software.then(|| GPU_FALLBACK.to_owned()),
            outdated.then(|| {
                format!(
                    "{} was recompiled by an older version of Re:Code. Recompile it again from the library to get the latest runtime improvements.",
                    game.name
                )
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !notes.is_empty() {
            self.menus.message = Some(notes.join("\n\n"));
        }
        self.game = Some(game);
        // the new game's cameras see what the settings say, and it plays in the room the player's in
        self.camera = None;
        self.apply_camera();
        self.microphone = None;
        self.apply_microphone();
        self.link_room();
        // nothing left open holds the game back
        self.menus.menu_open = false;
        self.menus.settings_open = false;
        self.menus.game_settings = None;
        self.keyboard.release();
        self.paused = false;
        self.next_frame = Instant::now();
        Ok(())
    }

    fn back_to_library(&mut self) {
        self.game = None;
        self.overlay_corner = None;
        if let Some(room) = &self.room {
            room.playing("");
        }
        if let Some(audio) = &self.audio {
            audio.clear();
        }
        self.menus.menu_open = false;
        self.right_mouse_dragging = false;
        if self.mouse_locked {
            self.set_mouse_lock(false, false);
        }
        self.keyboard.release();
        // what the game had of its own goes w/ it
        self.active = self.settings.clone();
        self.single_screen.reset();
        self.quick_swap_return_layout = None;
        self.apply_layout();
        self.update_window_title();
    }

    fn load_rom_window_icon(&self) -> Option<Icon> {
        let rom = self.options.rom.as_deref()?;
        let title = zakuro_fs::Title::load(Path::new(rom)).ok()?;
        let smdh = library::Smdh::parse(title.exefs_file("icon")?)?;
        Icon::from_rgba(smdh.icon, library::ICON_SIZE as u32, library::ICON_SIZE as u32).ok()
    }

    fn update_window_title(&self) {
        if let Some(window) = &self.window {
            let prefix = window_prefix();
            let title = match &self.game {
                Some(game) => format!("{prefix} - {} - {}", game.name, game.system.status_line()),
                None => prefix,
            };
            window.set_title(&title);
        }
    }

    fn set_mouse_lock(&mut self, locked: bool, notify: bool) {
        if locked {
            if let Some(window) = &self.window {
                let grabbed = window
                    .set_cursor_grab(CursorGrabMode::Locked)
                    .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
                if let Err(error) = grabbed {
                    log::warn!("cursor grab unavailable: {error}");
                }
                window.set_cursor_visible(false);
            }
            self.mouse_locked = true;
            self.mouse_down = false;
            self.keyboard.touch(None);
            self.mouse_delta = (0.0, 0.0);
            if notify {
                self.menus.toast = Some(("Mouse camera locked (F2 to release)".to_owned(), Instant::now()));
            }
        } else {
            let was_locked = self.mouse_locked;
            if let Some(window) = &self.window {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                window.set_cursor_visible(true);
            }
            self.mouse_locked = false;
            self.mouse_delta = (0.0, 0.0);
            self.mouse_c_stick = (0.0, 0.0);
            if notify && was_locked {
                self.menus.toast = Some(("Mouse camera unlocked".to_owned(), Instant::now()));
            }
        }
    }

    fn current_single_screen_spec(&self) -> SingleScreenSpec {
        self.single_screen.spec(
            self.active.single_screen_mode,
            self.active.pip_corner,
            self.program_id(),
        )
    }

    fn sync_single_screen_backend(&mut self) {
        let spec = self.current_single_screen_spec();
        if let Some(backend) = &mut self.backend {
            backend.set_single_screen(spec);
        }
    }

    fn cycle_single_screen_mode(&mut self) {
        self.startup_hud = None;
        self.single_screen.deck_focus_override = false;
        if self.active.layout != Screens::SingleScreen {
            self.set_layout(Screens::SingleScreen);
        }
        let next = self.active.single_screen_mode.next();
        self.settings.single_screen_mode = next;
        self.settings.save();
        self.active.single_screen_mode = next;
        self.sync_single_screen_backend();
        self.menus.toast = Some((format!("Single-screen HUD: {}", next.name()), Instant::now()));
    }

    fn toggle_fps_60(&mut self) {
        self.settings.decode_fps_60 = !self.settings.decode_fps_60;
        self.active.decode_fps_60 = self.settings.decode_fps_60;
        self.settings.save();
        sync_decode_runtime_env(&self.active, self.detected_input_family, self.data_dir.as_deref());
        let label = if self.active.decode_fps_60 { "60 FPS" } else { "30 FPS" };
        self.menus.toast = Some((format!("Target frame rate: {label}"), Instant::now()));
    }

    fn cycle_pip_corner(&mut self) {
        let next = self.active.pip_corner.next();
        self.settings.pip_corner = next;
        self.settings.save();
        self.active.pip_corner = next;
        self.sync_single_screen_backend();
        self.menus.toast = Some((format!("PiP corner: {}", next.name()), Instant::now()));
    }

    fn quick_swap_screens(&mut self) {
        if self.active.layout == Screens::SingleScreen {
            let deck_on = self.single_screen.toggle_deck_focus();
            self.sync_single_screen_backend();
            self.menus.toast = Some((
                format!("Dual deck focus: {}", if deck_on { "on" } else { "auto" }),
                Instant::now(),
            ));
            return;
        }
        let next = match self.active.layout {
            Screens::BottomOnly => self.quick_swap_return_layout.take().unwrap_or(Screens::TopOnly),
            Screens::TopOnly => {
                self.quick_swap_return_layout = Some(Screens::TopOnly);
                Screens::BottomOnly
            }
            other => {
                self.quick_swap_return_layout = Some(other);
                Screens::BottomOnly
            }
        };
        self.active.layout = next;
        self.apply_layout();
        self.menus.toast = Some((format!("Screen view: {}", next.name()), Instant::now()));
    }

    /// arranges the screens another way
    fn set_layout(&mut self, layout: Screens) {
        self.startup_layout = None;
        self.quick_swap_return_layout = None;
        self.settings.layout = layout;
        self.settings.save();
        self.active = self.settings.for_game(self.program_id());
        if let Some(top_shape) = self.startup_widescreen {
            self.active.top_shape = top_shape;
        }
        if let Some(hud) = self.startup_hud {
            self.active.single_screen_mode = hud;
        }
        self.apply_layout();
        self.menus.toast = Some((format!("Layout: {}", layout.name()), Instant::now()));
    }

    /// cycles top screen aspect ratio (5:3 -> 16:9 -> 21:9) and syncs DECODE_WIDESCREEN_ASPECT live
    fn set_top_shape(&mut self, top_shape: settings::TopShape) {
        self.startup_widescreen = None;
        self.settings.top_shape = top_shape;
        self.settings.save();
        self.active = self.settings.for_game(self.program_id());
        if let Some(layout) = self.startup_layout {
            self.active.layout = layout;
        }
        if let Some(hud) = self.startup_hud {
            self.active.single_screen_mode = hud;
        }
        self.apply_layout();
        self.menus.toast = Some((format!("Aspect ratio: {}", top_shape.name()), Instant::now()));
    }

    fn key(&mut self, event: KeyEvent, consumed: bool) {
        let pressed = event.state == ElementState::Pressed;
        let PhysicalKey::Code(code) = event.physical_key else { return };
        // Escape cancels a pending controller button or C-stick override rebind
        if pressed && code == KeyCode::Escape && (self.menus.rebinding_pad.take().is_some() || self.menus.rebinding_cstick.take().is_some()) {
            return;
        }
        // a binding waiting for a key takes it, Escape leaves it as it was
        if let (true, Some(index)) = (pressed, self.menus.rebinding) {
            self.menus.rebinding = None;
            if code != KeyCode::Escape {
                if let Some((_, key)) = self.settings.keys.all_mut().into_iter().nth(index) {
                    *key = code;
                }
                self.apply_settings();
            }
            return;
        }
        if code == KeyCode::Tab && !event.repeat && !self.settings.keys.binds(KeyCode::Tab) {
            // fast forward while it's held
            self.fast_forward_key = pressed && self.game.is_some();
        }
        if pressed && !event.repeat {
            match code {
                KeyCode::Escape if self.game.is_some() => {
                    if self.mouse_locked {
                        self.set_mouse_lock(false, false);
                    }
                    self.right_mouse_dragging = false;
                    self.menus.menu_open = !self.menus.menu_open;
                    self.keyboard.release();
                    return;
                }
                KeyCode::F1 => {
                    self.paused = !self.paused;
                    log::info!("{}", if self.paused { "paused" } else { "resumed" });
                }
                KeyCode::F2 if self.mouse_camera_enabled && self.game.is_some() && !self.menus.over_game() => {
                    self.set_mouse_lock(!self.mouse_locked, true);
                }
                KeyCode::F3 => self.toggle_fps_60(),
                KeyCode::F4 => self.cycle_pip_corner(),
                KeyCode::F6 => self.cycle_single_screen_mode(),
                KeyCode::F8 => self.quick_swap_screens(),
                KeyCode::F9 => self.set_layout(self.active.layout.next()),
                KeyCode::F10 => self.set_top_shape(self.active.top_shape.next()),
                KeyCode::F11 => self.toggle_fullscreen(),
                KeyCode::F5 if self.game.is_some() => self.save_state(),
                KeyCode::F7 if self.game.is_some() => self.load_state(),
                _ => {}
            }
        }
        let to_game = self.game.is_some()
            && !self.menus.over_game()
            && !consumed
            && !self.gui.as_ref().is_some_and(Gui::wants_keyboard);
        // Quick-touch hotkeys (3..9) trigger verified P10_EXE Digivice/Map/Menu coordinates even with F2 mouse-lock active
        if to_game && pressed && !event.repeat && !self.settings.keys.binds(code) {
            if let Some(qa) = QuickTouchAction::from_keycode(code) {
                self.single_screen.trigger_action(qa);
                self.menus.toast = Some((format!("Touch: {}", qa.toast_name()), Instant::now()));
                return;
            }
        }
        // blowing into the mic while M is held
        if code == KeyCode::KeyM && !event.repeat && !self.settings.keys.binds(KeyCode::KeyM) && (to_game || !pressed) {
            self.blow(pressed);
        }
        // letting go always gets thru, so no button stays held
        if to_game || !pressed {
            if to_game && pressed && self.detected_input_family != InputGlyphFamily::KeyboardMouse {
                self.detected_input_family = InputGlyphFamily::KeyboardMouse;
                sync_decode_runtime_env(&self.active, self.detected_input_family, self.data_dir.as_deref());
            }
            self.keyboard.key(event.physical_key, pressed);
        }
    }

    /// takes in the controllers' buttons, a binding waiting for one takes it, and Home opens and closes the menu over the game
    fn poll_gamepads(&mut self) {
        let pressed = self.gamepads.poll();
        if let Some(fam) = self.gamepads.take_recent_family() {
            if self.detected_input_family != fam {
                self.detected_input_family = fam;
                sync_decode_runtime_env(&self.active, self.detected_input_family, self.data_dir.as_deref());
            }
        }
        // Tilting the right analog stick while rebinding a C-stick direction resets it to analog Right stick (auto).
        if let Some(index) = self.menus.rebinding_cstick {
            if self.gamepads.right_stick_tilted() {
                self.menus.rebinding_cstick = None;
                if let Some((_, bound)) = self.settings.pad.cstick_all_mut().into_iter().nth(index) {
                    *bound = None;
                }
                self.apply_settings();
                self.menus.toast = Some(("C-stick set to Right stick (auto)".to_owned(), Instant::now()));
            }
        }
        for &button in &pressed {
            if let Some(index) = self.menus.rebinding_cstick.take() {
                if let Some((_, bound)) = self.settings.pad.cstick_all_mut().into_iter().nth(index) {
                    *bound = Some(button);
                }
                self.apply_settings();
            } else if let Some(index) = self.menus.rebinding_pad.take() {
                if let Some((_, bound)) = self.settings.pad.all_mut().into_iter().nth(index) {
                    *bound = button;
                }
                self.apply_settings();
            } else if button == gilrs::Button::Mode && self.game.is_some() {
                if self.mouse_locked {
                    self.set_mouse_lock(false, false);
                }
                self.right_mouse_dragging = false;
                self.menus.menu_open = !self.menus.menu_open;
                self.keyboard.release();
            }
        }
        if self.game.is_some() && !self.menus.over_game() && self.menus.rebinding_pad.is_none() && self.menus.rebinding_cstick.is_none() {
            let l3_unbound = self
                .settings
                .pad
                .map()
                .iter()
                .all(|&(_, bound)| bound != gilrs::Button::LeftThumb);
            let l3_holding = l3_unbound && self.gamepads.holding(gilrs::Button::LeftThumb);
            if let Some(ev) = self.single_screen.update_gamepad_chords(l3_holding, &pressed, Instant::now()) {
                match ev {
                    PadHudEvent::ToggleDeckFocus => self.quick_swap_screens(),
                    PadHudEvent::Triggered(qa) => {
                        self.menus.toast = Some((format!("Touch: {}", qa.toast_name()), Instant::now()));
                    }
                }
            }
        }
    }

    /// is the pointer busy w/ something other than the game
    fn pointer_taken(&self, consumed: bool) -> bool {
        consumed || self.game.is_none() || self.menus.menu_open || self.gui.as_ref().is_some_and(Gui::wants_pointer)
    }

    /// touches the bottom screen while the button is down over it
    fn touch(&mut self) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        let bottom = touch_viewport(
            size.width,
            size.height,
            self.layout.screens(),
            self.orientation.screen_orientation(),
            self.top_shape.width(),
            self.active.integer_scale,
            self.current_single_screen_spec(),
        );
        // w/ the top screen alone there's nothing to touch
        let Some((bottom, uv_crop)) = bottom else {
            self.keyboard.touch(None);
            return;
        };
        let x = self.cursor.0 - bottom.x;
        let y = self.cursor.1 - bottom.y;
        let inside = x >= 0.0 && y >= 0.0 && x < bottom.width && y < bottom.height;
        self.keyboard.touch((self.mouse_down && inside).then(|| {
            let (local_u, local_v) = (x / bottom.width, y / bottom.height);
            let (local_u, local_v) = match self.orientation {
                Orientation::North => (local_u, local_v),
                Orientation::East => (local_v, 1.0 - local_u),
                Orientation::South => (1.0 - local_u, 1.0 - local_v),
                Orientation::West => (1.0 - local_v, local_u),
            };
            let u = (uv_crop[0] + local_u * uv_crop[2]).clamp(0.0, 1.0);
            let v = (uv_crop[1] + local_v * uv_crop[3]).clamp(0.0, 1.0);
            (((u * 320.0) as u16).min(319), ((v * 240.0) as u16).min(239))
        }));
    }

    /// tilts the console while the right mouse button is held toward cursor movement;
    /// releasing returns the gyroscope orientation upright
    fn tilt(&mut self) {
        // radians a pixel, and the furthest it goes, a quarter turn
        const PER_PIXEL: f32 = 0.01;
        let tilt = match (self.tilting_from, &self.window) {
            (Some((x, y)), Some(window)) => {
                let scale = window.scale_factor() as f32;
                let (dx, dy) = ((self.cursor.0 - x) / scale, (self.cursor.1 - y) / scale);
                let distance = dx.hypot(dy);
                let angle = (distance * PER_PIXEL).min(std::f32::consts::FRAC_PI_2);
                if distance > 0.0 { [dx / distance * angle, dy / distance * angle] } else { [0.0; 2] }
            }
            _ => [0.0; 2],
        };
        self.keyboard.tilt(tilt);
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(window) = &self.window {
            let full = window.fullscreen().is_some();
            if !full {
                self.maximized_before_full_screen = window.is_maximized();
                self.resize_after_full_screen = false;
            }
            window.set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
            // the layout may have changed meanwhile, full screen kept the window's size thru it
            // a window maximized b4 comes back maximized, resizing it would take it out of that
            if full && self.resize_after_full_screen && !self.maximized_before_full_screen {
                let _ = window.request_inner_size(self.window_size());
            }
        }
    }

    fn apply_volume(&self) {
        if let Some(audio) = &self.audio {
            audio.set_volume(if self.settings.mute { 0.0 } else { self.settings.volume });
        }
    }

    /// saves the settings and puts to use what can change right away
    fn apply_settings(&mut self) {
        let prev_active = self.active.clone();
        self.settings.save();
        let next_active = self.settings.for_game(self.program_id());
        if next_active.layout != prev_active.layout {
            self.startup_layout = None;
            self.quick_swap_return_layout = None;
        }
        if next_active.top_shape != prev_active.top_shape {
            self.startup_widescreen = None;
        }
        if next_active.single_screen_mode != prev_active.single_screen_mode {
            self.startup_hud = None;
        }
        self.active = next_active;
        if let Some(layout) = self.startup_layout {
            self.active.layout = layout;
        }
        if let Some(hud) = self.startup_hud {
            self.active.single_screen_mode = hud;
        }
        if let Some(top_shape) = self.startup_widescreen {
            self.active.top_shape = top_shape;
        }
        if let Some(game) = &mut self.game {
            if game.system.gpu.interpolates() != self.active.frame_interpolation {
                let on = game.system.set_interpolation(self.active.frame_interpolation);
                log::info!("frame interpolation {}", if on { "on" } else { "off" });
            }
            // games read the 3D slider every frame
            let slider = self.active.slider_3d();
            if game.system.config.slider_3d != slider {
                game.system.set_slider_3d(slider);
            }
        }
        self.apply_camera();
        self.apply_microphone();
        self.keyboard.set_keys(self.settings.keys.clone());
        self.gamepads.set_buttons(self.settings.pad.clone());
        self.apply_volume();
        self.apply_layout();
        sync_decode_runtime_env(&self.active, self.detected_input_family, self.data_dir.as_deref());
        sync_dump_textures_runtime(
            &self.active,
            self.options.dump_textures.as_deref(),
            self.data_dir.as_deref(),
            self.program_id().or(Some(single_screen::DECODE_PROGRAM_ID)),
        );
        if let Some(dir) = &self.data_dir {
            if !env_truthy_local("DECODE_VANILLA") {
                let _ = std::fs::write(dir.join("lang.txt"), format!("{}\n", self.active.decode_lang.code_str()));
            }
        }
    }

    /// gives the running game's cameras what the settings say they see, when it isn't what they have
    fn apply_camera(&mut self) {
        let wanted = (self.settings.camera, self.settings.camera_picture.clone());
        let Some(game) = &mut self.game else { return };
        if self.camera.as_ref() == Some(&wanted) {
            return;
        }
        game.system.camera = match &wanted {
            (CameraSource::Webcam, _) => Some(Box::new(camera::Webcam::default())),
            (CameraSource::Picture, Some(path)) => match camera::DynamicPictureCamera::open(path) {
                Ok(picture) => {
                    log::info!("the cameras see {}", path.display());
                    Some(Box::new(picture))
                }
                Err(error) => {
                    self.menus.message = Some(error);
                    None
                }
            },
            _ => None,
        };
        self.camera = Some(wanted);
    }

    /// gives the running game's mic what the settings say it hears, when it isn't what it has
    fn apply_microphone(&mut self) {
        let wanted = self.settings.microphone;
        let Some(game) = &mut self.game else { return };
        if self.microphone == Some(wanted) {
            return;
        }
        let device = wanted == MicrophoneSource::Computer;
        let mut microphone = microphone::HostMicrophone::new(device, self.blowing.clone());
        // a game already listening goes on listening to the new one
        if game.system.services.mic.is_sampling() {
            zakuro_core::microphone::Microphone::sampling(&mut microphone, true);
        }
        game.system.microphone = Some(Box::new(microphone));
        self.microphone = Some(wanted);
    }

    /// starts or stops blowing into the mic
    fn blow(&mut self, on: bool) {
        if self.blowing.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
            log::debug!("{} into the microphone", if on { "blowing" } else { "no longer blowing" });
        }
    }

    /// puts the screens' arrangement and the window scale to use, sizing the window to them
    fn apply_layout(&mut self) {
        sync_widescreen_env(self.active.top_shape);
        let single_spec = self.current_single_screen_spec();
        if let Some(backend) = &mut self.backend {
            backend.set_top_width(self.active.top_shape.width());
            backend.set_scaling(self.active.filter.screens(), self.active.integer_scale);
            backend.set_stereo(self.active.stereo());
            backend.set_single_screen(single_spec);
        }
        let scale = if self.options.scale.is_none() { self.active.scale.max(1) } else { self.scale };
        if scale != self.scale || self.active.layout != self.layout || self.active.orientation != self.orientation || self.active.top_shape != self.top_shape {
            self.scale = scale;
            self.layout = self.active.layout;
            self.orientation = self.active.orientation;
            self.top_shape = self.active.top_shape;
            if let Some(backend) = &mut self.backend {
                backend.set_layout(self.layout.screens());
                backend.set_orientation(self.orientation.screen_orientation());
            }
            // a full screen or maximized window keeps its size, resizing it would take it out of that, full screen fits it on leaving
            match &self.window {
                Some(window) if window.fullscreen().is_some() => self.resize_after_full_screen = true,
                Some(window) if !window.is_maximized() => {
                    let _ = window.request_inner_size(self.window_size());
                }
                _ => {}
            }
        }
    }

    /// the window size that fits the screens at the chosen scale
    fn window_size(&self) -> winit::dpi::Size {
        let (width, height) = self.layout.screens().size(self.top_shape.width());
        let (width, height) = match self.orientation.screen_orientation().is_portrait() {
            true => (height, width),
            false => (width, height)
        };
        // scaled by whole numbers, a desktop scaled by 125% say would leave a border,
        // so the window gets whole multiples of the screens' pixels
        if let (true, Some(window)) = (self.active.integer_scale, &self.window) {
            let times = (self.scale as f64 * window.scale_factor()).round().max(1.0) as u32;
            return winit::dpi::PhysicalSize::new(width * times, height * times).into();
        }
        winit::dpi::LogicalSize::new(width * self.scale, height * self.scale).into()
    }

    /// resolves the host C compiler or the local Zig toolchain managed by Re:Code,
    /// or else Zig downloaded first when the player said yes to it
    /// w/ none of those there's none, it asks whether to download Zig for games, or says what's missing
    fn toolchain(&mut self, games: &[Wanted]) -> Option<Toolchain> {
        let tools = zig::tools_dir(self.data_dir.as_deref());
        let error = match recomp3ds::compile::check(None) {
            Ok(compiler) => return Some(Toolchain::Ready(compiler)),
            Err(error) => error,
        };
        if let Some(compiler) = tools.as_deref().and_then(zig::installed) {
            return Some(Toolchain::Ready(compiler));
        }
        match tools {
            Some(tools) if self.download_compiler && zig::download_size().is_some() && zig::can_download() => return Some(Toolchain::Download(tools)),
            Some(_) if zig::download_size().is_some() && zig::can_download() => self.menus.compiler_offer = Some(games.to_vec()),
            Some(_) if zig::download_size().is_some() => {
                self.menus.message = Some(format!("Recompiling needs a C compiler (gcc or clang), or curl or wget for Re:Code to download one: {error}."));
            }
            _ => self.menus.message = Some(format!("Recompiling needs a C compiler: {error}.")),
        }
        None
    }

    /// puts games in line to recompile after the ones already there, each getting its turn once the one b4 it is done
    /// download says the player agreed to download a compiler if there's none
    fn recompile(&mut self, games: Vec<Wanted>, download: bool) {
        self.download_compiler = download;
        if self.toolchain(&games).is_none() {
            return;
        }
        for game in games {
            let running = self.jobs.iter().any(|job| job.program_id == game.program_id && !job.stage().finished());
            if !running && !self.waiting.iter().any(|waiting| waiting.program_id == game.program_id) {
                self.waiting.push(game);
            }
        }
        self.next_recompile();
    }

    /// starts the game next in line, when none is recompiling
    fn next_recompile(&mut self) {
        if self.waiting.is_empty() || self.jobs.iter().any(|job| !job.stage().finished()) {
            return;
        }
        // a compiler can have stopped being there (its download failed or got cancelled), and it asks again for the ones left
        let Some(toolchain) = self.toolchain(&self.waiting.clone()) else {
            self.waiting.clear();
            return;
        };
        self.download_compiler = false;
        let wanted = self.waiting.remove(0);
        self.jobs.retain(|job| job.program_id != wanted.program_id);
        // a scan may have taken it out of the library meanwhile
        if let Some(game) = self.library.games.iter().find(|game| game.path == wanted.path) {
            let update = game.update.as_ref().map(|update| update.path.as_path());
            self.jobs.push(Job::start(&game.path, update, game.program_id, &game.name, self.data_dir.as_deref(), toolchain));
        }
    }

    /// tells about recompiles as they finish, and starts the next
    fn poll_jobs(&mut self) {
        let mut finished = Vec::new();
        for job in &mut self.jobs {
            if !job.announced && job.stage().finished() {
                job.announced = true;
                finished.push((job.program_id, job.name.clone(), job.stage()));
            }
        }
        for (program_id, name, stage) in finished {
            match stage {
                Stage::Done => {
                    self.library.recompiled(program_id);
                    // a game told to run on the interpreter stays on it
                    let playing = self.game.as_ref().is_some_and(|game| {
                        game.system.config.find_recompiled && game.system.title.as_ref().is_some_and(|title| title.program_id() == program_id)
                    });
                    let installed = zakuro_core::recompiled::installed(program_id);
                    if let (true, Some(game), Some(path)) = (playing, self.game.as_mut(), installed) {
                        // from here on the game runs on the new code, no reset needed
                        match zakuro_core::loader::swap_recompiled(&mut game.system, &path) {
                            Ok(()) => self.menus.message = Some(format!("{name} is recompiled, and it runs on the new code now.")),
                            Err(error) => {
                                log::warn!("could not switch {name} to its new code, {error}");
                                self.menus.message = Some(format!("{name} is recompiled. Reset it from the menu, Esc, to run it on the new code."));
                            }
                        }
                    }
                }
                // others can fail b4 anyone reads this, in a long line
                Stage::Failed(error) if error != "cancelled" => {
                    let failed = format!("Recompiling {name} failed, {error}");
                    self.menus.message = Some(self.menus.message.take().map_or(failed.clone(), |earlier| format!("{earlier}\n\n{failed}")));
                }
                _ => {}
            }
        }
        self.next_recompile();
    }

    fn act(&mut self, action: Action, event_loop: &ActiveEventLoop) {
        match action {
            Action::Play(path) => {
                if let Err(error) = self.play(&path) {
                    self.menus.message = Some(error);
                }
            }
            Action::Recompile(games) => self.recompile(games, false),
            Action::DownloadCompiler(games) => self.recompile(games, true),
            Action::Mods(program_id) => {
                if let Some(data_dir) = &self.data_dir {
                    let folder = zakuro_core::mods::dir(data_dir, program_id);
                    let made = std::fs::create_dir_all(folder.join("romfs")).and_then(|()| std::fs::create_dir_all(folder.join("textures")));
                    match made {
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The mods folder can't be made: {error}")),
                    }
                }
            }
            Action::CancelRecompile(program_id) => {
                self.waiting.retain(|waiting| waiting.program_id != program_id);
                for job in self.jobs.iter().filter(|job| job.program_id == program_id) {
                    job.cancel();
                }
            }
            Action::CancelWaiting => self.waiting.clear(),
            Action::ChooseFolder => {
                if let Some(folder) = rfd::FileDialog::new().set_title("Where your games are").pick_folder() {
                    self.settings.games = Some(folder.clone());
                    self.settings.save();
                    self.library.scan(&folder);
                }
            }
            Action::SaveState => self.save_state(),
            Action::LoadState => self.load_state(),
            Action::HostRoom => self.host_room(),
            Action::JoinRoom => {
                let address = self.settings.room_address.clone();
                self.join_room(&address);
            }
            Action::LeaveRoom => self.leave_room(),
            Action::DlpJoin(index) => self.join_download_play(index),
            Action::DlpLeave => {
                if let Some(guest) = &mut self.dlp_guest {
                    guest.leave();
                }
                self.dlp_own = None;
            }
            Action::ChooseCameraPicture => {
                let picked = rfd::FileDialog::new()
                    .set_title("A picture for the cameras")
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"])
                    .pick_file();
                if let Some(file) = picked {
                    self.settings.camera = CameraSource::Picture;
                    self.settings.camera_picture = Some(file);
                    self.apply_settings();
                }
            }
            Action::ChooseBackground => {
                let picked = rfd::FileDialog::new()
                    .set_title("A picture for the library")
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "webp", "bmp"])
                    .pick_file();
                if let Some(file) = picked {
                    self.settings.background = Some(file);
                    self.settings.save();
                }
            }
            Action::Rescan => {
                if let Some(folder) = self.settings.games.clone() {
                    self.library.scan(&folder);
                }
            }
            Action::Resume => {
                self.menus.menu_open = false;
                self.keyboard.release();
            }
            Action::Reset => {
                if let Some(path) = self.game.as_ref().map(|game| game.path.clone()) {
                    if let Err(error) = self.play(&path) {
                        self.menus.message = Some(error);
                    }
                }
            }
            Action::Library => self.back_to_library(),
            Action::Fullscreen => self.toggle_fullscreen(),
            Action::CopyReport => {
                if let (Some(game), Some(gui)) = (&self.game, &self.gui) {
                    gui.ctx.copy_text(report::text(&game.name, &game.system));
                    self.menus.message = Some("The game's details and the end of the log are copied. Paste them in your report and fill in what happens.".into());
                }
            }
            Action::Cheat(index, on) => {
                let Some(game) = &mut self.game else { return };
                let program_id = game.system.title.as_ref().map_or(0, |title| title.program_id());
                let Some(cheat) = game.system.cheats.get_mut(index) else { return };
                cheat.enabled = on;
                log::info!("{} {} {}", if cheat.builtin { "enhancement" } else { "cheat" }, cheat.name, if on { "on" } else { "off" });
                if cheat.builtin {
                    // an enhancement stays on for the game in the settings
                    let names = self.settings.enhancements.entry(format!("{program_id:016X}")).or_default();
                    names.retain(|name| *name != cheat.name);
                    if on {
                        names.push(cheat.name.clone());
                    }
                    self.settings.save();
                } else {
                    self.save_cheats();
                }
            }
            Action::AddCheat(name, code) => {
                let lines: Vec<String> = code.lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect();
                if lines.iter().any(|line| !zakuro_core::cheats::is_code(line)) {
                    self.menus.message = Some("Some of those lines aren't codes like 00000000 00000000, the cheat skips them.".into());
                }
                if let Some(game) = &mut self.game {
                    let name = match name.trim() {
                        "" => format!("Cheat {}", game.system.cheats.len() + 1),
                        name => name.to_owned(),
                    };
                    let mut cheat = zakuro_core::cheats::Cheat::new(&name, lines, Vec::new());
                    cheat.enabled = true;
                    game.system.cheats.push(cheat);
                }
                self.save_cheats();
            }
            Action::ReloadCheats => {
                if let (Some(path), Some(game)) = (self.cheats_path(), &mut self.game) {
                    let enhancements: Vec<_> = game.system.cheats.drain(..).filter(|cheat| cheat.builtin).collect();
                    game.system.cheats = zakuro_core::cheats::load(&path);
                    game.system.cheats.extend(enhancements);
                }
            }
            Action::CheatsFolder => {
                if let Some(folder) = self.cheats_path().and_then(|path| path.parent().map(Path::to_owned)) {
                    match std::fs::create_dir_all(&folder) {
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The cheats folder can't be made: {error}")),
                    }
                }
            }
            Action::OpenTexturesFolder => {
                let program_id = self.program_id().unwrap_or(single_screen::DECODE_PROGRAM_ID);
                if let Some(data_dir) = &self.data_dir {
                    let folder = zakuro_core::mods::dir(data_dir, program_id).join("textures");
                    match std::fs::create_dir_all(&folder) {
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The textures folder can't be made: {error}")),
                    }
                }
            }
            Action::OpenDumpTexturesFolder => {
                let program_id = self.program_id().unwrap_or(single_screen::DECODE_PROGRAM_ID);
                if let Some(folder) = resolve_dump_textures_dir(
                    self.options.dump_textures.as_deref(),
                    self.data_dir.as_deref(),
                    Some(program_id),
                ) {
                    match std::fs::create_dir_all(&folder) {
                        Ok(()) => show_folder(&folder),
                        Err(error) => self.menus.message = Some(format!("The texture dump folder can't be made: {error}")),
                    }
                }
            }
            Action::Quit => event_loop.exit(),
            Action::OpenSetup => {
                self.game = None;
                self.overlay_corner = None;
                self.menus.menu_open = false;
                self.setup_open = true;
            }
            Action::Settings => self.apply_settings(),
            Action::Keyboard(text, button) => {
                if let Some(game) = &mut self.game {
                    game.system.answer_keyboard(&text, button);
                }
            }
        }
    }

    fn step(&mut self, event_loop: &ActiveEventLoop) {
        if self.stop {
            event_loop.exit();
            return;
        }
        let now = Instant::now();
        if now > self.next_frame + CATCH_UP_LIMIT {
            self.next_frame = now;
        }
        self.library.poll();
        self.poll_jobs();
        self.poll_gamepads();
        if let Some(rx) = &self.auto_room_rx {
            if let Ok(result) = rx.try_recv() {
                self.auto_room_rx = None;
                match result {
                    Ok(room) => {
                        log::info!("connected to Colosseum wireless room");
                        self.room = Some(room);
                        self.link_room();
                    }
                    Err(err) => {
                        log::warn!("background Colosseum room connection unavailable: {err}");
                    }
                }
            }
        }
        // a room that went away takes the game's local wireless w/ it
        if self.room.as_ref().is_some_and(|room| !room.open()) {
            self.leave_room();
            self.menus.message = Some("The room closed, or the connection to it was lost.".into());
        }
        self.download_play();

        // a game waiting on its keyboard waits for the user, not running
        let typing = self.game.as_ref().is_some_and(|game| game.system.keyboard_request().is_some());
        if (typing || self.menus.over_game()) && self.mouse_locked {
            self.set_mouse_lock(false, false);
        }
        let playing = self.game.is_some() && !self.paused && !self.menus.over_game() && !typing;
        // Tab or a controller's right trigger, or the right stick's click while ZR has the trigger, whichever no console button is on
        let free = |button: gilrs::Button| self.settings.pad.map().iter().all(|&(_, bound)| bound != button);
        let trigger = [gilrs::Button::RightTrigger2, gilrs::Button::RightThumb].into_iter().find(|&button| free(button));
        let pad = self.focused || !self.options.focus_pad;
        let fast = playing && (self.fast_forward_key || (pad && trigger.is_some_and(|trigger| self.gamepads.holding(trigger))));
        if fast {
            // the output waits out fast forward instead of running dry
            if let Some(audio) = &self.audio {
                audio.hold();
            }
        }
        if fast != self.fast_forwarding {
            self.fast_forwarding = fast;
            if !fast {
                // back at the console's pace, w/ no sound piled up
                if let Some(audio) = &self.audio {
                    audio.clear();
                }
                self.next_frame = Instant::now();
            }
        }
        if playing {
            let start = Instant::now();
            self.emulate();
            self.spent.emulating.add(start.elapsed());
        } else if let Some(audio) = &self.audio {
            // the sound stops w/ the game, which isn't falling behind
            audio.hold();
        }

        self.next_frame += FRAME_TIME;
        if fast {
            self.next_frame = match self.options.fast_forward {
                // n frames in one frame's time, never more than a frame behind
                Some(times) => (self.next_frame - FRAME_TIME + FRAME_TIME / times).max(Instant::now() - FRAME_TIME),
                // nothing to wait for
                None => Instant::now(),
            };
        }
        // behind the schedule, showing the frame would wait on the display, so it goes unshown, a few at most
        // a presenter that doesn't wait (mailbox mode) shows them all, a game that couldn't keep up showed a fifth of its frames
        // fast forward shows them at the console's frame rate, waiting on the display for no more
        let behind = Instant::now() > self.next_frame;
        let waits = self.backend.as_ref().is_some_and(Backend::waits_for_display);
        let unshown = if fast { Instant::now() < self.next_shown } else { skips_showing(playing, behind, waits, self.skipped) };
        if unshown {
            self.skipped += 1;
        } else {
            self.skipped = 0;
            let start = Instant::now();
            self.present(event_loop);
            // the next one a frame later, or right away after falling behind, at the console's rate on average
            self.next_shown = (self.next_shown + FRAME_TIME).max(Instant::now() - FRAME_TIME);
            self.spent.showing.add(start.elapsed());
            self.shown += 1;
        }

        if self.last_title_update.elapsed() >= Duration::from_millis(500) {
            let shown = self.shown as f32 / self.last_title_update.elapsed().as_secs_f32();
            self.shown = 0;
            self.last_title_update = Instant::now();
            if let Some(game) = &self.game {
                let Spent { emulating, showing } = std::mem::take(&mut self.spent);
                log::debug!(
                    target: "recode::fps",
                    "{:.1} frames simulated and {shown:.1} shown a second, simulation took {emulating}, presentation {showing}",
                    game.fps
                );
            }
            self.update_window_title();
            let underruns = self.audio.as_ref().map_or(0, |audio| audio.take_underruns());
            if underruns > 0 && playing {
                log::warn!("the sound ran dry {underruns} times, the emulation is falling behind");
            }
        }

        let now = Instant::now();
        if now < self.next_frame {
            std::thread::sleep(self.next_frame - now);
        }
    }

    /// runs one frame of the game
    fn emulate(&mut self) {
        let raw_mouse_delta = std::mem::take(&mut self.mouse_delta);
        let mouse_active = self.mouse_camera_enabled && (self.right_mouse_dragging || self.mouse_locked);
        let invert_y = std::env::var("DECODE_INVERT_MOUSE_Y").as_deref() == Ok("1");
        step_mouse_camera(
            &mut self.mouse_c_stick,
            raw_mouse_delta,
            mouse_active,
            self.mouse_sens,
            invert_y,
        );

        let Some(game) = &mut self.game else { return };
        let input = match &mut game.replay {
            Some(replay) => replay.input(game.frame),
            // with --focus-pad, a window in front of the game keeps the controller
            None => {
                let mut state = if self.options.focus_pad && !self.focused {
                    self.keyboard.state()
                } else {
                    self.gamepads.apply(self.keyboard.state())
                };
                if self.mouse_c_stick != (0.0, 0.0) {
                    state.c_stick_x = (state.c_stick_x + self.mouse_c_stick.0).clamp(-1.0, 1.0);
                    state.c_stick_y = (state.c_stick_y + self.mouse_c_stick.1).clamp(-1.0, 1.0);
                }
                self.single_screen.apply_to_input(&mut state);
                state
            }
        };
        game.frame += 1;
        if let Some(recorder) = &mut game.recorder {
            recorder.record(input);
        }
        game.system.set_input(input);
        let outcome = game.system.run_frame();
        let running_id = game.system.title.as_ref().map(|t| t.program_id());
        self.single_screen.update_from_memory(running_id, &mut game.system.memory);
        // the overlay reads the game the program was built on, not another one its library opened
        let ours = self.linked.as_ref().is_none_or(|linked| game.system.title.as_ref().is_some_and(|title| title.program_id() == linked.program_id()));
        if let Some(overlay) = self.overlay.as_mut().filter(|_| ours) {
            let text = overlay.frame(&mut game.system.memory);
            self.overlay_corner = text.corner;
            if let Some(notice) = text.notice {
                self.menus.toast = Some((notice, Instant::now()));
            }
        }
        game.count_frame();
        let sound = game.system.take_audio();
        // fast forward plays no sound, there's too much of it too soon
        if let (Some(audio), false) = (&self.audio, self.fast_forwarding) {
            audio.push(&sound);
        }
        match outcome {
            FrameOutcome::Completed => self.sync_single_screen_backend(),
            FrameOutcome::Exited => {
                log::info!("the title exited");
                self.back_to_library();
            }
            FrameOutcome::Faulted => {
                log::error!("the title stopped on a fault");
                let errors = game.system.fatal_errors.join("; ");
                if !errors.is_empty() {
                    log::error!("{errors}");
                }
                let message = format!("The game stopped on a fault. {errors}");
                self.menus.report = Some((message.clone(), report::text(&game.name, &game.system)));
                self.menus.message = Some(message);
                self.back_to_library();
            }
        }
    }

    /// the name the player goes by, the console's too
    fn nickname(&self) -> String {
        match self.settings.nickname.trim() {
            "" => "Player".into(),
            name => name.chars().take(10).collect(),
        }
    }

    /// gives the running game the room the player's in, and tells the room the game
    fn link_room(&mut self) {
        let Some(game) = &mut self.game else { return };
        game.system.room = self.room.as_ref().map(|room| room.link());
        if let Some(room) = &self.room {
            room.playing(&game.name);
        }
    }

    /// opens a room on the port chosen, and joins it
    fn host_room(&mut self) {
        let name = match self.settings.room_name.trim() {
            "" => format!("{}'s room", self.nickname()),
            name => name.to_owned(),
        };
        let password = self.menus.room_password.clone();
        match zakuro_core::room::Server::start(self.settings.room_port, &name, &password, 16) {
            Ok(server) => {
                let address = format!("127.0.0.1:{}", server.port());
                self.room_server = Some(server);
                self.join_room(&address);
                if self.room.is_none() {
                    self.room_server = None;
                }
            }
            Err(error) => self.menus.message = Some(format!("The room could not be opened on port {}, {error}", self.settings.room_port)),
        }
    }

    /// joins the room at address
    fn join_room(&mut self, address: &str) {
        let password = self.menus.room_password.clone();
        match zakuro_core::room::Connection::join(address.trim(), &self.nickname(), &password) {
            Ok(room) => {
                self.room = Some(room);
                self.link_room();
            }
            Err(error) => self.menus.message = Some(format!("Could not join the room, {error}.")),
        }
    }

    /// leaves the room, and closes it when it's this program's
    fn leave_room(&mut self) {
        self.dlp_guest = None;
        self.room = None;
        self.room_server = None;
        if let Some(game) = &mut self.game {
            game.system.room = None;
        }
    }

    /// Download Play as a guest, hears the offers in the room while no game runs and starts the child once the host's game begins
    fn download_play(&mut self) {
        let Some(room) = self.room.as_ref().filter(|_| self.game.is_none()) else {
            self.dlp_guest = None;
            return;
        };
        let guest = self.dlp_guest.get_or_insert_with(|| zakuro_core::download_play::Guest::new(room.link()));
        guest.poll();
        match guest.end() {
            Some(zakuro_core::download_play::Phase::Begun { child, reboot }) => {
                let own = self.dlp_own.take();
                let path = match child {
                    Some(child) => self.keep_child(&child),
                    None => own.ok_or_else(|| "the game to download went missing".to_owned()),
                };
                let started = path.and_then(|path| {
                    self.wireless_reboot = Some(reboot);
                    self.play(&path)
                });
                if let Err(error) = started {
                    self.wireless_reboot = None;
                    self.menus.message = Some(format!("Download Play could not start the game, {error}."));
                }
            }
            Some(zakuro_core::download_play::Phase::Failed(why)) => {
                self.dlp_own = None;
                self.menus.message = Some(format!("Download Play stopped, {why}."));
            }
            _ => {}
        }
    }

    /// takes part in the Download Play offer at index, w/ the player's own copy of the child when the folder has one
    fn join_download_play(&mut self, index: usize) {
        let node = zakuro_core::download_play::node(self.settings.console_id, &self.nickname());
        let Some(guest) = &mut self.dlp_guest else { return };
        let Some(heard) = guest.offers().get(index) else { return };
        let (host, child) = (heard.host, heard.offer.child);
        self.dlp_own = self.library.children.iter().find(|own| own.title_id == child).map(|own| own.path.clone());
        guest.join(host, node, self.dlp_own.is_some());
    }

    /// keeps a child the host sent, for it to run from
    fn keep_child(&self, child: &[u8]) -> Result<PathBuf, String> {
        let cia = zakuro_fs::Cia::read(child).map_err(|_| "the host sent something that isn't a game".to_owned())?;
        let folder = self.data_dir.clone().unwrap_or_else(std::env::temp_dir).join("dlp");
        let path = folder.join(format!("{:016X}.cia", cia.title_id));
        std::fs::create_dir_all(&folder).and_then(|()| std::fs::write(&path, child)).map_err(|error| error.to_string())?;
        Ok(path)
    }

    /// the file of a slot of the running game's save states
    fn state_path(&self, slot: u8) -> Option<PathBuf> {
        let program_id = self.game.as_ref()?.system.title.as_ref()?.program_id();
        Some(self.save_root.as_ref()?.join("states").join(format!("{program_id:016X}")).join(format!("{slot}.state")))
    }

    /// saves the running game's state to the slot chosen
    fn save_state(&mut self) {
        let slot = self.menus.slot;
        let Some(path) = self.state_path(slot) else { return };
        let Some(game) = &mut self.game else { return };
        let started = Instant::now();
        let saved = game.system.save_state().and_then(|bytes| {
            let parent = path.parent().expect("a state's file is in a folder");
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            // written beside it first, so a state cut short never replaces a whole one
            let partial = path.with_extension("state.new");
            std::fs::write(&partial, &bytes).and_then(|()| std::fs::rename(&partial, &path)).map_err(|error| error.to_string())
        });
        match saved {
            Ok(()) => {
                log::info!("saved the state to {} in {:?}", path.display(), started.elapsed());
                self.menus.toast = Some((format!("Saved to slot {slot}"), Instant::now()));
            }
            Err(error) => self.menus.message = Some(format!("The state could not be saved, {error}")),
        }
        // the time it took isn't the game's to make up
        self.next_frame = Instant::now();
    }

    /// loads the running game's state from the slot chosen
    fn load_state(&mut self) {
        let slot = self.menus.slot;
        let Some(path) = self.state_path(slot) else { return };
        let Some(game) = &mut self.game else { return };
        let loaded = std::fs::read(&path)
            .map_err(|error| match error.kind() {
                std::io::ErrorKind::NotFound => format!("Slot {slot} has no state saved."),
                _ => format!("The state could not be read, {error}"),
            })
            .and_then(|bytes| game.system.load_state(&bytes).map_err(|error| format!("The state could not be loaded, {error}.")));
        match loaded {
            Ok(()) => {
                log::info!("loaded the state from {}", path.display());
                self.menus.toast = Some((format!("Loaded slot {slot}"), Instant::now()));
                self.menus.menu_open = false;
                // the overlay's line was about the memory b4, the next frame gives the one about the state
                self.overlay_corner = None;
                if let Some(audio) = &self.audio {
                    audio.clear();
                }
            }
            Err(error) => self.menus.message = Some(error),
        }
        self.next_frame = Instant::now();
    }

    /// the file of the running game's cheats
    fn cheats_path(&self) -> Option<PathBuf> {
        let program_id = self.game.as_ref()?.system.title.as_ref()?.program_id();
        Some(zakuro_core::cheats::path(self.data_dir.as_ref()?, program_id))
    }

    /// writes the running game's cheats to their file
    fn save_cheats(&mut self) {
        let (Some(path), Some(game)) = (self.cheats_path(), &self.game) else { return };
        if let Err(error) = zakuro_core::cheats::save(&path, &game.system.cheats) {
            self.menus.message = Some(format!("The cheats can't be saved: {error}"));
        }
    }

    /// the menus, and the actions they asked for, done
    fn interface(&mut self, event_loop: &ActiveEventLoop) -> Overlay {
        // when the chosen slot was saved to, while the menu shows it
        let saved = self
            .menus
            .menu_open
            .then(|| self.state_path(self.menus.slot))
            .flatten()
            .and_then(|path| std::fs::metadata(path).ok()?.modified().ok())
            .map(ago);
        let program_id = self.program_id();
        let single_spec = self.current_single_screen_spec();
        let (Some(gui), Some(window)) = (&mut self.gui, &self.window) else { return Overlay::default() };
        let show_fps = self.settings.show_fps;
        let game = self.game.as_ref().map(|game| (game.name.clone(), game.fps, game.system.recompiled.is_some()));
        let fast = self.fast_forwarding;
        let keyboard = self.game.as_ref().and_then(|game| game.system.keyboard_request().cloned());
        let room = self.room.as_ref().filter(|_| self.menus.multiplayer_open).map(|connection| {
            let members = connection.members();
            menus::RoomView {
                name: connection.room().to_owned(),
                download_play: self.dlp_guest.as_ref().map(|guest| download_play_view(guest, &members, &self.library)),
                members: members.into_iter().map(|member| (member.nickname, member.game)).collect(),
                port: self.room_server.as_ref().map(|server| server.port()),
            }
        });
        let cheats = self.game.as_ref().filter(|_| self.menus.cheats_open).map(|game| {
            game.system.cheats.iter().map(|cheat| (cheat.name.clone(), cheat.enabled, cheat.notes.join("\n"), cheat.builtin)).collect::<Vec<_>>()
        });
        let is_single_layout = self.layout == Screens::SingleScreen;
        let win_px = (window.inner_size().width.max(1), window.inner_size().height.max(1));
        let top_w = self.top_shape.width();
        let int_scale = self.active.integer_scale;
        let cursor_px = self.cursor;
        let mouse_locked = self.mouse_locked;
        let l3_held = self.single_screen.l3_chord_active();
        let mut hud_action = None;
        let active_movie = self
            .game
            .as_ref()
            .and_then(|g| g.system.active_movie_playback().map(|(p, ms)| (p.to_owned(), ms)));
        let sub_enabled = self.active.cutscene_subtitles;
        let sub_lang = self.active.decode_lang.code_str();
        let subtitles = &self.subtitles;
        let setup_open = self.setup_open;
        let setup = &mut self.setup;
        let has_games_folder = self.settings.games.is_some();
        let mut setup_actions = Vec::new();
        let corner = self.overlay_corner.clone().filter(|_| game.is_some());
        let (menus, library, settings, jobs, waiting) = (&mut self.menus, &self.library, &mut self.settings, &self.jobs, &self.waiting);
        let mut actions = Vec::new();
        let overlay = gui.frame(window, |ui| {
            match &game {
                Some((name, fps, recompiled)) => {
                    if let Some((movie_path, elapsed_ms)) = &active_movie {
                        subtitles.draw(ui.ctx(), movie_path, *elapsed_ms, sub_lang, sub_enabled);
                    }
                    if is_single_layout && !menus.over_game() && keyboard.is_none() {
                        hud_action = draw_single_screen_hud(
                            ui.ctx(),
                            win_px,
                            top_w,
                            int_scale,
                            single_spec,
                            cursor_px,
                            mouse_locked,
                            l3_held,
                        );
                    }
                    actions.extend(menus.game(ui, name, program_id, show_fps.then_some(*fps), *recompiled, fast, jobs, waiting.len(), saved.as_deref()));
                    if let Some(text) = &corner {
                        menus::corner(ui.ctx(), text);
                    }
                }
                None if setup_open => {
                    setup_actions = setup.draw(ui, settings, has_games_folder);
                }
                None => actions.extend(menus.library(ui, library, settings, jobs, waiting)),
            }
            actions.extend(menus.settings(ui.ctx(), settings, false));
            if menus.multiplayer_open {
                actions.extend(menus.multiplayer(ui.ctx(), settings, room.as_ref()));
            }
            if let Some(cheats) = &cheats {
                actions.extend(menus.cheats(ui.ctx(), cheats));
            }
            if let Some(request) = &keyboard {
                actions.extend(menus.keyboard(ui.ctx(), request));
            }
            actions.extend(menus.compiler_offer(ui.ctx()));
            menus.message(ui.ctx());
        });
        self.library.changed = false;
        if let Some(ha) = hud_action {
            match ha {
                HudOverlayAction::QuickTouch(qa) => {
                    self.single_screen.trigger_action(qa);
                    self.menus.toast = Some((format!("Touch: {}", qa.toast_name()), Instant::now()));
                }
                HudOverlayAction::ToggleDeckFocus => self.quick_swap_screens(),
            }
        }
        for action in actions {
            self.act(action, event_loop);
        }
        for sa in setup_actions {
            self.handle_setup_action(sa);
        }
        overlay
    }

    fn handle_setup_action(&mut self, action: SetupAction) {
        match action {
            SetupAction::BrowseRom => {
                let picked = rfd::FileDialog::new()
                    .set_title("Select decrypted Digimon World Re:Digitize Decode ROM")
                    .add_filter("3DS ROM images", &["3ds", "cci", "cxi", "cia"])
                    .pick_file();
                if let Some(path) = picked {
                    self.setup.validate_and_select_rom(path);
                }
            }
            SetupAction::AddModFolder => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Select LayeredFS or RomFS mod folder")
                    .pick_folder()
                {
                    self.setup.add_mod_or_patch(folder);
                }
            }
            SetupAction::AddPatchFile => {
                if let Some(file) = rfd::FileDialog::new()
                    .set_title("Select .ips or .bps ExeFS patch")
                    .add_filter("Patches", &["ips", "bps"])
                    .pick_file()
                {
                    self.setup.add_mod_or_patch(file);
                }
            }
            SetupAction::ClearMods => self.setup.mod_paths.clear(),
            SetupAction::OpenLibrary => self.setup_open = false,
            SetupAction::InstallAndLaunch(info) => {
                let data_dir = self
                    .data_dir
                    .clone()
                    .or_else(default_data_dir)
                    .unwrap_or_else(|| PathBuf::from("port/data"));
                if let Err(err) = setup_ui::install_from_setup(
                    &info,
                    &data_dir,
                    self.settings.decode_lang,
                    &self.setup.mod_paths,
                ) {
                    self.setup.status_message = Some(err);
                    return;
                }
                self.settings.save();
                self.active = self.settings.clone();
                sync_widescreen_env(self.active.top_shape);
                sync_decode_runtime_env(&self.active, self.detected_input_family, Some(&data_dir));
                self.subtitles.ensure_loaded(Some(&data_dir));
                self.setup_open = false;
                if let Err(err) = self.play(&info.path) {
                    self.setup_open = true;
                    self.setup.status_message = Some(err);
                }
            }
        }
    }

    fn present(&mut self, event_loop: &ActiveEventLoop) {
        let overlay = self.interface(event_loop);
        let blank = |screen: Screen| ((std::sync::Arc::new(Vec::new()), screen.width(), screen.height()), None);
        // the right eye's picture only while the 3D shows
        let stereo = self.active.stereo != settings::Stereo3d::Off;
        let (top, bottom, right) = match &mut self.game {
            Some(game) => (
                shown(&mut game.system, Screen::Top),
                shown(&mut game.system, Screen::Bottom),
                stereo.then(|| shown_right(&mut game.system)).flatten(),
            ),
            None => (blank(Screen::Top), blank(Screen::Bottom), None),
        };
        let right = right.unwrap_or_else(|| blank(Screen::Top));
        let Some(backend) = &mut self.backend else { return };
        let (((top, top_width, top_height), top_gpu), ((bottom, bottom_width, bottom_height), bottom_gpu)) = (top, bottom);
        let ((right, right_width, right_height), right_gpu) = right;
        let result = backend.present(
            ScreenImage { width: top_width, height: top_height, pixels: &top, gpu: top_gpu },
            ScreenImage { width: bottom_width, height: bottom_height, pixels: &bottom, gpu: bottom_gpu },
            ScreenImage { width: right_width, height: right_height, pixels: &right, gpu: right_gpu },
            &overlay,
        );
        match result {
            Ok(()) | Err(PresentError::OutOfDate) => {}
            Err(error) => {
                log::error!("presentation failed: {error}");
                event_loop.exit();
            }
        }
    }
}

/// what the multiplayer window shows of Download Play, the offers in the room and where the guest is
fn download_play_view(guest: &zakuro_core::download_play::Guest, members: &[zakuro_core::room::Member], library: &Library) -> menus::DlpView {
    use zakuro_core::download_play::Phase;
    let offers = guest
        .offers()
        .iter()
        .map(|heard| {
            let offer = &heard.offer;
            let smdh = library::Smdh::parse(&offer.smdh);
            let own = library.children.iter().any(|own| own.title_id == offer.child);
            let blocked = if offer.guests >= offer.most {
                Some("The host's game takes no more guests.".to_owned())
            } else if !offer.sends_child && !own {
                Some(
                    "The game to download is encrypted on the card, so either player needs a decrypted copy of it: \
                     decrypt the .cia in the card's Download Play partition with GodMode9 and put it in the games folder."
                        .to_owned(),
                )
            } else {
                None
            };
            menus::OfferView {
                child: offer.child,
                title: smdh.as_ref().map(|smdh| smdh.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| format!("{:016X}", offer.child)),
                host: members.iter().find(|member| member.mac == heard.host).map(|member| member.nickname.clone()).unwrap_or_default(),
                icon: smdh.map(|smdh| smdh.icon),
                guests: offer.guests,
                most: offer.most,
                blocked,
            }
        })
        .collect();
    let doing = guest.phase().map(|phase| match phase {
        Phase::Asking => ("Asking the host to join.".to_owned(), None),
        Phase::Waiting => ("Joined. The game downloads once the host starts it.".to_owned(), None),
        Phase::Receiving { got, total } => ("Downloading the game.".to_owned(), Some(*got as f32 / (*total).max(1) as f32)),
        Phase::Ready => ("Ready. Waiting for the host to start the game.".to_owned(), None),
        Phase::Begun { .. } => ("Starting the game.".to_owned(), None),
        Phase::Failed(why) => (why.clone(), None),
    });
    menus::DlpView { offers, doing }
}

/// a screen as the presenter takes it, straight from the GPU when it shares the renderer's device and the GPU drew
/// what the screen shows, otherwise its pixels
fn shown(system: &mut System, screen: Screen) -> (zakuro_core::Screen, Option<GpuScreen>) {
    if let Some(gpu) = system.gpu_screen(screen) {
        let scale = system.gpu.scale();
        return ((std::sync::Arc::new(Vec::new()), screen.width() * scale, screen.height() * scale), Some(gpu));
    }
    (system.read_screen_scaled(screen), None)
}

/// the top screen's picture for the right eye, like shown gives the screens, when the game draws in 3D
fn shown_right(system: &mut System) -> Option<(zakuro_core::Screen, Option<GpuScreen>)> {
    if let Some(gpu) = system.gpu_right_eye() {
        let scale = system.gpu.scale();
        return Some(((std::sync::Arc::new(Vec::new()), Screen::Top.width() * scale, Screen::Top.height() * scale), Some(gpu)));
    }
    system.read_right_eye_scaled().map(|screen| (screen, None))
}

/// window and UI title prefix (defaults to "Digimon Re:Digitize Re:Code", overridable via DECODE_WINDOW_PREFIX)
pub(crate) fn window_prefix() -> String {
    let legacy_key: String = [
        90u8, 65, 75, 85, 82, 79, 95, 87, 73, 78, 68, 79, 87, 95, 80, 82, 69, 70, 73, 88,
    ]
    .into_iter()
    .map(char::from)
    .collect();
    std::env::var("DECODE_WINDOW_PREFIX")
        .or_else(|_| std::env::var(&legacy_key))
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "Digimon Re:Digitize Re:Code".to_owned())
}

fn mouse_camera_enabled_from_env() -> bool {
    std::env::var("DECODE_NO_MOUSE_CAMERA")
        .map(|v| {
            let trimmed = v.trim();
            trimmed != "1" && !trimmed.eq_ignore_ascii_case("true")
        })
        .unwrap_or(true)
}

fn mouse_sensitivity_from_env() -> f32 {
    std::env::var("DECODE_MOUSE_SENS")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| v.clamp(0.001, 1.0))
        .unwrap_or(0.035)
}

fn step_mouse_camera(
    stick: &mut (f32, f32),
    delta: (f32, f32),
    active: bool,
    sensitivity: f32,
    invert_y: bool,
) {
    if !active {
        *stick = (0.0, 0.0);
        return;
    }
    if delta.0 != 0.0 || delta.1 != 0.0 {
        let cx = (delta.0 * sensitivity).clamp(-1.0, 1.0);
        let raw_y = if invert_y { delta.1 } else { -delta.1 };
        let cy = (raw_y * sensitivity).clamp(-1.0, 1.0);
        *stick = (cx, cy);
    } else {
        const DECAY: f32 = 0.45;
        const SNAP_ZERO: f32 = 0.02;
        stick.0 *= DECAY;
        stick.1 *= DECAY;
        if stick.0.abs() < SNAP_ZERO {
            stick.0 = 0.0;
        }
        if stick.1.abs() < SNAP_ZERO {
            stick.1 = 0.0;
        }
    }
}

fn set_env_live(name: &str, value: &str) {
    std::env::set_var(name, value);
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetEnvironmentVariableA(name: *const u8, value: *const u8) -> i32;
        }
        let mut c_name = Vec::with_capacity(name.len() + 1);
        c_name.extend_from_slice(name.as_bytes());
        c_name.push(0);
        let mut c_val = Vec::with_capacity(value.len() + 1);
        c_val.extend_from_slice(value.as_bytes());
        c_val.push(0);
        unsafe {
            let _ = SetEnvironmentVariableA(c_name.as_ptr(), c_val.as_ptr());
        }
    }
}

fn env_truthy_local(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| {
        let t = v.trim();
        !t.is_empty() && t != "0" && !t.eq_ignore_ascii_case("false")
    })
}

fn sync_decode_runtime_env(settings: &Settings, detected_family: InputGlyphFamily, data_dir: Option<&Path>) {
    if env_truthy_local("DECODE_VANILLA") {
        set_env_live("DECODE_FPS", "30");
        set_env_live("DECODE_NO_SUBTITLES", "1");
        set_env_live("DECODE_INPUT_GLYPHS", "3ds");
        set_env_live("DECODE_BUTTON_LABELS", "");
        zakuro_gpu::pack::set_active_prompt_variant(zakuro_gpu::pack::PromptVariant::Nintendo);
        zakuro_gpu::pack::set_active_pack_locale(zakuro_gpu::pack::PackLocale::Japanese);
        return;
    }
    set_env_live("DECODE_FPS", if settings.decode_fps_60 { "60" } else { "30" });
    set_env_live("DECODE_NO_SUBTITLES", if settings.cutscene_subtitles { "0" } else { "1" });
    set_env_live("DECODE_NO_ANALOG_CAMERA", if settings.right_stick_camera { "0" } else { "1" });
    set_env_live("DECODE_INVERT_CAM_X", if settings.right_stick_invert_x { "1" } else { "0" });
    set_env_live("DECODE_INVERT_CAM_Y", if settings.right_stick_invert_y { "1" } else { "0" });
    let sens = format!("{:.3}", settings.right_stick_sensitivity.clamp(0.25, 2.5));
    set_env_live("DECODE_CAM_SENS", &sens);

    let family = settings.button_prompts.resolve(detected_family);
    set_env_live("DECODE_INPUT_GLYPHS", family.code_str());
    let labels_csv = match family {
        InputGlyphFamily::KeyboardMouse => settings.keys.button_labels_csv(),
        InputGlyphFamily::Xbox | InputGlyphFamily::PlayStation => settings.pad.button_labels_csv(family),
        InputGlyphFamily::Nintendo => String::new(),
    };
    set_env_live("DECODE_BUTTON_LABELS", &labels_csv);
    zakuro_gpu::pack::set_active_prompt_variant(family.prompt_variant());

    let lang = settings.decode_lang.code_str();
    set_env_live("DECODE_LANG", lang);
    zakuro_gpu::pack::set_active_pack_locale(settings.decode_lang.pack_locale());
    if let Some(dir) = data_dir {
        let strings_dir = dir.join("strings");
        let file = match settings.decode_lang {
            DecodeTextLang::English => strings_dir.join("strings_en_shared.json"),
            DecodeTextLang::Portuguese => strings_dir.join("strings_pt_shared.json"),
            DecodeTextLang::Spanish => strings_dir.join("strings_es_shared.json"),
            DecodeTextLang::Japanese => {
                set_env_live("DECODE_STRINGS_FILE", "");
                return;
            }
        };
        if file.is_file() {
            set_env_live("DECODE_STRINGS_FILE", &file.to_string_lossy());
        }
    }
}

fn resolve_dump_textures_dir(
    cli_dir: Option<&str>,
    data_dir: Option<&Path>,
    program_id: Option<u64>,
) -> Option<PathBuf> {
    if let Some(dir) = cli_dir.filter(|s| !s.trim().is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let id = program_id.unwrap_or(single_screen::DECODE_PROGRAM_ID);
    data_dir.map(|root| root.join("dumps").join("textures").join(format!("{id:016X}")))
}

fn sync_dump_textures_runtime(
    settings: &Settings,
    cli_dir: Option<&str>,
    data_dir: Option<&Path>,
    program_id: Option<u64>,
) {
    let enabled = settings.dump_textures || cli_dir.is_some();
    let dir = if enabled {
        resolve_dump_textures_dir(cli_dir, data_dir, program_id)
    } else {
        None
    };
    let scale = settings.dump_textures_scale.clamp(1, 8);
    zakuro_gpu::pack::set_dump_textures(dir, scale);
}

fn sync_widescreen_env(shape: settings::TopShape) {
    set_env_live("DECODE_WIDESCREEN_ASPECT", shape.aspect_env_value());
}

/// keeps the renderer kind referenced even when a backend feature is off
const _: RendererKind = RendererKind::Software;

#[cfg(test)]
mod tests {
    use super::*;

    /// a frame only goes unshown while the game runs behind w/ a presenter that waits for the display, a few in a row at most
    #[test]
    fn frames_go_unshown_only_when_showing_would_wait() {
        assert!(skips_showing(true, true, true, 0));
        assert!(skips_showing(true, true, true, MAX_SKIPPED - 1));
        assert!(!skips_showing(true, true, true, MAX_SKIPPED), "a few in a row at most");
        assert!(!skips_showing(true, true, false, 0), "mailbox shows every frame");
        assert!(!skips_showing(true, false, true, 0), "on time");
        assert!(!skips_showing(false, true, true, 0), "paused");
    }

    #[test]
    fn mouse_camera_converts_delta_and_decays_smoothly_to_zero() {
        let mut stick = (0.0, 0.0);
        step_mouse_camera(&mut stick, (20.0, -10.0), true, 0.035, false);
        assert!((stick.0 - 0.70).abs() < 1e-5);
        assert!((stick.1 - 0.35).abs() < 1e-5);

        // stationary frames decay smoothly to exact 0.0
        for _ in 0..8 {
            step_mouse_camera(&mut stick, (0.0, 0.0), true, 0.035, false);
        }
        assert_eq!(stick, (0.0, 0.0));

        // clamping at [-1.0, 1.0]
        step_mouse_camera(&mut stick, (100.0, 100.0), true, 0.035, false);
        assert_eq!(stick, (1.0, -1.0));

        // inactive resets immediately
        step_mouse_camera(&mut stick, (10.0, 10.0), false, 0.035, false);
        assert_eq!(stick, (0.0, 0.0));
    }

    #[test]
    fn widescreen_env_sync_updates_process_env() {
        sync_widescreen_env(settings::TopShape::Wide16x9);
        assert_eq!(std::env::var("DECODE_WIDESCREEN_ASPECT").as_deref(), Ok("1.777778"));
        sync_widescreen_env(settings::TopShape::Wide21x9);
        assert_eq!(std::env::var("DECODE_WIDESCREEN_ASPECT").as_deref(), Ok("2.333333"));
        sync_widescreen_env(settings::TopShape::Console);
        assert_eq!(std::env::var("DECODE_WIDESCREEN_ASPECT").as_deref(), Ok("1.666667"));
    }
}
