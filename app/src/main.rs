//! Standalone native PC runtime for Digimon Re:Digitize Re:Code.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use serde::{Deserialize, Serialize};

mod embedded_data;
mod save_data;
mod tui;

const DECODE_PROGRAM_ID: u64 = 0x0004_0000_000A_FC00;
const DECODE_MOD_ID_DIR: &str = "00040000000AFC00";
const DECODE_DLL_NAME: &str = "00040000000afc00.dll";
const RECODE_CONFIG_FILE: &str = "recode_config.json";
const INSTALLED_ROM_FILE: &str = "installed_rom.txt";
const ACTIVE_LANG_FILE: &str = "lang.txt";
const DEFAULT_ROM_NAME: &str = "Digimon World Re-Digitize Decode (Japan).3ds";
const ROM_EXTENSIONS: [&str; 4] = ["3ds", "cci", "cxi", "cia"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RecodeModsConfig {
    #[serde(default = "default_true_bool")]
    hd_textures_4x: bool,
    #[serde(default)]
    rearise_3d_models: bool,
}

fn default_true_bool() -> bool {
    true
}

impl Default for RecodeModsConfig {
    fn default() -> Self {
        Self {
            hd_textures_4x: true,
            rearise_3d_models: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RecodeColosseumConfig {
    #[serde(default = "default_true_bool")]
    online_enabled: bool,
    #[serde(default = "default_colosseum_server_url")]
    server_url: String,
    #[serde(default = "default_colosseum_room_host")]
    room_host: String,
    #[serde(default = "default_true_bool")]
    streetpass_sync: bool,
    #[serde(default = "default_tamer_name")]
    tamer_name: String,
    #[serde(default)]
    qr_image_path: String,
}

fn default_colosseum_server_url() -> String {
    "https://api.digimonrevival.com".to_owned()
}

fn default_colosseum_room_host() -> String {
    "wss://colosseum.digimonrevival.com/ws/uds".to_owned()
}

fn default_tamer_name() -> String {
    "Taiga".to_owned()
}

impl Default for RecodeColosseumConfig {
    fn default() -> Self {
        Self {
            online_enabled: true,
            server_url: default_colosseum_server_url(),
            room_host: default_colosseum_room_host(),
            streetpass_sync: true,
            tamer_name: default_tamer_name(),
            qr_image_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct RecodeConfig {
    #[serde(default = "default_cfg_version")]
    version: u32,
    #[serde(default)]
    rom_path: String,
    #[serde(default = "default_cfg_lang")]
    language: String,
    #[serde(default = "default_cfg_renderer")]
    renderer: String,
    #[serde(default = "default_cfg_scale")]
    resolution_scale: u32,
    #[serde(default = "default_true_bool")]
    fps_60: bool,
    #[serde(default = "default_cfg_widescreen")]
    widescreen: String,
    #[serde(default = "default_cfg_layout")]
    layout: String,
    #[serde(default = "default_cfg_auto")]
    single_screen_hud: String,
    #[serde(default = "default_cfg_auto")]
    button_prompts: String,
    #[serde(default = "default_true_bool")]
    cutscene_subtitles: bool,
    #[serde(default)]
    fullscreen: bool,
    #[serde(default = "default_cfg_volume")]
    volume: f32,
    #[serde(default)]
    mute: bool,
    #[serde(default)]
    mods: RecodeModsConfig,
    #[serde(default)]
    colosseum: RecodeColosseumConfig,
}

fn default_cfg_version() -> u32 {
    1
}
fn default_cfg_lang() -> String {
    "pt".to_owned()
}
fn default_cfg_renderer() -> String {
    "vulkan".to_owned()
}
fn default_cfg_scale() -> u32 {
    3
}
fn default_cfg_widescreen() -> String {
    "16:9".to_owned()
}
fn default_cfg_layout() -> String {
    "single".to_owned()
}
fn default_cfg_auto() -> String {
    "auto".to_owned()
}
fn default_cfg_volume() -> f32 {
    1.0
}

impl Default for RecodeConfig {
    fn default() -> Self {
        Self {
            version: 1,
            rom_path: String::new(),
            language: default_cfg_lang(),
            renderer: default_cfg_renderer(),
            resolution_scale: default_cfg_scale(),
            fps_60: true,
            widescreen: default_cfg_widescreen(),
            layout: default_cfg_layout(),
            single_screen_hud: default_cfg_auto(),
            button_prompts: default_cfg_auto(),
            cutscene_subtitles: true,
            fullscreen: false,
            volume: 1.0,
            mute: false,
            mods: RecodeModsConfig::default(),
            colosseum: RecodeColosseumConfig::default(),
        }
    }
}

const USAGE: &str = "\
Digimon Re:Digitize Re:Code - Standalone Native PC Runtime

Usage:
  \"Digimon Re-Digitize Re-Code.exe\" [rom.3ds|.cci|.cxi|.cia] [options]
  \"Digimon Re-Digitize Re-Code.exe\" --install <rom-path> [--lang <ja|en|pt|es|path>] [--patch <ips|bps|mod-dir>]

Zero-Argument 1-Click Launch:
  Running Digimon Re-Digitize Re-Code.exe with no arguments automatically resolves the
  installed ROM (port/data/installed_rom.txt or workspace root), loads embedded or port/data/
  recompiled code, enables 16:9 widescreen + Single-Screen Smart HUD, and starts the game.

Installer & Re:Code Options:
  --install <rom-path>             Validate decrypted Decode ROM (TitleID 00040000000AFC00,
                                   NoCrypto=true), register data/installed_rom.txt,
                                   and optionally install patches/mods and active language
  --config <recode_config.json>    Load runtime & mod settings from JSON config written by
                                   the Digimon Revival launcher (default: data/recode_config.json)
  --room <wss://...|lan|host:port> Connect to Colosseum wireless UDS relay or LAN room
  --qr <image.png>                 Feed a QR Code PNG/JPG into cam:u for the Colosseum QR terminal
  --patch <ips|bps|mod-dir>        With --install: copy .ips/.bps into
                                   port/data/mods/00040000000AFC00/exefs/ or mod folder
                                   into port/data/mods/00040000000AFC00/romfs/
  --lang <ja|en|pt|es|path>        Set active text & texture language or strings JSON/TSV
  --button-prompts <mode>          Button prompt icons & tokens: auto (default), 3ds, xbox, ps, kb
  --fps <60|30>                    Target frame rate (default: 60, or 30 w/ --vanilla; F3 toggles)
  --no-subtitles                   Disable synchronized FMV cutscene subtitles
  --dump-textures <dir>            Dump rendered guest textures with CityHash64 PNG names
  --dump-textures-scale <1..8>     Nearest-neighbor integer upscale for dumped textures
  --texture-hashes <file>          Append observed guest texture hashes to file
  --setup                          Open the graphical First-Run ROM and mod setup screen
  --tui                            Open the interactive terminal setup wizard (auto on first run)
  --no-tui                         Disable automatic terminal setup wizard when ROM is missing
  --dump-setup-ui <file.png>       Render the First-Run Setup UI offscreen to PNG and exit
  --vanilla                        Disable all QoL/camera/translation mods & widescreen (1:1 3DS)
  --widescreen <off|16:9|21:9>     Top screen aspect ratio (default: 16:9, or off w/ --vanilla)
  --layout <mode>                  Screen layout: single (default), large_top, side_by_side,
                                   stacked (default w/ --vanilla), top_only, bottom_only
  --hud <mode>                     Single-screen HUD mode: auto (default), minimap, pip,
                                   deck, hidden

Runtime & Graphics Options:
  --renderer <vulkan|gl|software>  Presentation backend (default: vulkan)
  --rasterizer <hardware|software> 3D PICA200 rasterizer (default: hardware Vulkan GPU)
  --scale <n>                      Window scale multiplier (default: 2)
  --fullscreen                     Start in borderless fullscreen (F11 toggles)
  --mute                           Disable audio output
  --new3ds                         Emulate New 3DS hardware profile
  --interpreter                    Run pure ARM11 interpreter instead of recompiled code
  --strict-recomp                  Fault immediately on any ARM11 interpreter fallback
  --recompiled <path>              Explicit path to 00040000000afc00.dll or directory
  --data <dir>                     Use an isolated folder for assets, saves and quick saves
  --headless <frames>              Run offscreen without opening any window and print report
  --profile                        Collect and print CPU sampling profile
  --fast-forward <n>               Cap Tab fast-forward speed multiplier
  --state-save <file>              Save state after --headless run
  --state-load <file>              Load state file on startup
  -h, --help                       Show this help message
  -V, --version                    Show version information

In-Game PC Controls:
  Right-Click + Drag               Rotate 3D field camera (smooth C-Stick mouse-look)
  F2                               Lock/unlock cursor for hands-free 3D mouse-look
  3 / 4 / 5 / 6 / 7 / 8 / 9        Quick-touch Digivice / Items / Praise / Scold / Sleep / Map / Back
  L3 (Tap / Hold + D-Pad or Y/X)   Controller Dual-Deck toggle (tap) or Quick-Touch chords (hold)
  F4                               Cycle Single-Screen PiP corner (Top-Right -> Bottom-Right...)
  F6                               Cycle Single-Screen HUD (Auto -> Minimap -> PiP -> Deck -> Hidden)
  F8                               Toggle Dual-Deck focus (in Single-Screen) or swap touch screen
  F9                               Cycle screen layout (Single -> LargeTop -> SideBySide -> Stacked...)
  F10                              Cycle aspect ratio live (5:3 -> 16:9 -> 21:9)
  F11                              Toggle fullscreen
  F5 / F7                          Quick-save / Quick-load active state slot
  Tab (Hold)                       Fast-forward
  Esc                              Open pause & settings overlay (releases cursor lock)
";

#[derive(Debug, Default)]
struct ParsedCli {
    help: bool,
    version: bool,
    config_file: Option<PathBuf>,
    install_rom: Option<PathBuf>,
    patches: Vec<PathBuf>,
    lang: Option<String>,
    vanilla: bool,
    explicit_rom: Option<PathBuf>,
    explicit_data: Option<PathBuf>,
    explicit_recompiled: Option<PathBuf>,
    explicit_layout: Option<String>,
    explicit_hud: Option<String>,
    explicit_widescreen: Option<String>,
    explicit_fps: Option<String>,
    explicit_button_prompts: Option<String>,
    explicit_room: Option<String>,
    explicit_qr: Option<String>,
    dump_textures: Option<String>,
    dump_textures_scale: Option<String>,
    texture_hashes: Option<String>,
    no_subtitles: bool,
    setup: bool,
    tui: bool,
    no_tui: bool,
    dump_setup_ui: Option<String>,
    interpreter: bool,
    strict_recomp: bool,
    test_pattern: bool,
    forwarded: Vec<String>,
}

#[derive(Debug)]
struct ValidatedRom {
    canonical_path: PathBuf,
    program_id: u64,
    product_code: String,
    no_crypto: bool,
    version: u16,
}

fn set_process_env(name: &str, value: &str) {
    env::set_var(name, value);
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

fn set_process_env_if_unset(name: &str, value: &str) {
    if env::var_os(name).is_some_and(|v| !v.is_empty()) {
        return;
    }
    set_process_env(name, value);
}

fn clean_canonical_path(path: &Path) -> Result<PathBuf, String> {
    let canon = fs::canonicalize(path)
        .map_err(|e| format!("cannot resolve path '{}': {e}", path.display()))?;
    #[cfg(windows)]
    {
        let s = canon.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            if !stripped.starts_with(r"UNC\") {
                return Ok(PathBuf::from(stripped));
            }
        }
    }
    Ok(canon)
}

fn resolve_workspace_root(exe_path: &Path, cwd: &Path) -> PathBuf {
    if let Some(exe_dir) = exe_path.parent() {
        // Case 1: <root>/port/bin/Digimon Re-Digitize Re-Code.exe
        if exe_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
        {
            if let Some(port_dir) = exe_dir.parent() {
                if port_dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("port"))
                {
                    if let Some(root) = port_dir.parent() {
                        return root.to_path_buf();
                    }
                }
            }
        }
        // Case 2: <root>/port/Digimon Re-Digitize Re-Code.exe
        if exe_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("port"))
        {
            if let Some(root) = exe_dir.parent() {
                return root.to_path_buf();
            }
        }
        // Case 3: <root>/Digimon Re-Digitize Re-Code.exe where <root>/port exists
        let mut anc = Some(exe_dir);
        for _ in 0..4 {
            let Some(dir) = anc else { break };
            if dir.join("port").is_dir() {
                return dir.to_path_buf();
            }
            anc = dir.parent();
        }
    }

    if cwd.join("port").is_dir() {
        return cwd.to_path_buf();
    }
    if let Some(parent) = cwd.parent() {
        if parent.join("port").is_dir() {
            return parent.to_path_buf();
        }
    }
    exe_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cwd.to_path_buf())
}

fn resolve_default_data_dir(exe_path: &Path, workspace_root: &Path) -> PathBuf {
    if let Some(exe_dir) = exe_path.parent() {
        let beside_exe = exe_dir.join("data");
        if beside_exe.is_dir() {
            return beside_exe;
        }
        if exe_dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("bin"))
        {
            if let Some(parent) = exe_dir.parent() {
                let parent_data = parent.join("data");
                if parent_data.is_dir() {
                    return parent_data;
                }
            }
        }
    }
    let port_dir = workspace_root.join("port");
    if port_dir.is_dir() {
        return port_dir.join("data");
    }
    exe_path
        .parent()
        .map(|d| d.join("data"))
        .unwrap_or_else(|| workspace_root.join("data"))
}

fn load_recode_config(explicit_cfg: Option<&Path>, data_dir: &Path) -> Option<(PathBuf, RecodeConfig)> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = explicit_cfg {
        candidates.push(p.to_path_buf());
    }
    if let Ok(env_cfg) = env::var("DECODE_CONFIG") {
        let trimmed = env_cfg.trim();
        if !trimmed.is_empty() {
            candidates.push(PathBuf::from(trimmed));
        }
    }
    candidates.push(data_dir.join(RECODE_CONFIG_FILE));

    for path in candidates {
        if !path.is_file() {
            continue;
        }
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(cfg) = serde_json::from_str::<RecodeConfig>(&raw) {
                return Some((path, cfg));
            }
        }
    }
    None
}

fn try_delegate_to_revival_launcher(exe_path: &Path, game_dir: &Path) -> bool {
    let Some(exe_dir) = exe_path.parent() else { return false };
    let mut dir_cursor = Some(exe_dir);
    for _ in 0..4 {
        let Some(dir) = dir_cursor else { break };
        for candidate in [
            dir.join("Digimon Revival.exe"),
            dir.join("bin").join("Digimon Revival.exe"),
        ] {
            if candidate.is_file() {
                if process::Command::new(&candidate)
                    .arg("--game-dir")
                    .arg(game_dir)
                    .spawn()
                    .is_ok()
                {
                    return true;
                }
            }
        }
        dir_cursor = dir.parent();
    }
    false
}

fn parse_cli<I, S>(iter: I) -> Result<ParsedCli, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut parsed = ParsedCli::default();
    let mut args = iter.into_iter().map(Into::into);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                parsed.help = true;
                return Ok(parsed);
            }
            "-V" | "--version" => {
                parsed.version = true;
                return Ok(parsed);
            }
            "--config" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--config requires a <recode_config.json> path".to_owned())?;
                parsed.config_file = Some(PathBuf::from(val));
            }
            other if other.starts_with("--config=") => {
                parsed.config_file = Some(PathBuf::from(&other["--config=".len()..]));
            }
            "--room" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--room requires an address (<wss://...|lan|host:port>)".to_owned())?;
                parsed.explicit_room = Some(val);
            }
            other if other.starts_with("--room=") => {
                parsed.explicit_room = Some(other["--room=".len()..].to_owned());
            }
            "--qr" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--qr requires an image path".to_owned())?;
                parsed.explicit_qr = Some(val);
            }
            other if other.starts_with("--qr=") => {
                parsed.explicit_qr = Some(other["--qr=".len()..].to_owned());
            }
            "--install" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--install requires a <rom-path> argument".to_owned())?;
                parsed.install_rom = Some(PathBuf::from(val));
            }
            other if other.starts_with("--install=") => {
                parsed.install_rom = Some(PathBuf::from(&other["--install=".len()..]));
            }
            "--patch" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--patch requires an <ips|bps|mod-dir> path".to_owned())?;
                parsed.patches.push(PathBuf::from(val));
            }
            other if other.starts_with("--patch=") => {
                parsed
                    .patches
                    .push(PathBuf::from(&other["--patch=".len()..]));
            }
            "--lang" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--lang requires a value (<ja|en|pt|es|path>)".to_owned())?;
                parsed.lang = Some(val);
            }
            other if other.starts_with("--lang=") => {
                parsed.lang = Some(other["--lang=".len()..].to_owned());
            }
            "--vanilla" => {
                parsed.vanilla = true;
            }
            "--setup" => {
                parsed.setup = true;
            }
            "--tui" | "--setup-tui" => {
                parsed.tui = true;
            }
            "--no-tui" => {
                parsed.no_tui = true;
            }
            "--no-subtitles" => {
                parsed.no_subtitles = true;
            }
            "--dump-setup-ui" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--dump-setup-ui requires a PNG output path".to_owned())?;
                parsed.dump_setup_ui = Some(val);
            }
            "--fps" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--fps requires a value (60 or 30)".to_owned())?;
                if val != "60" && val != "30" {
                    return Err(format!("invalid --fps value '{val}' (expected 60 or 30)"));
                }
                parsed.explicit_fps = Some(val);
            }
            other if other.starts_with("--fps=") => {
                let val = &other["--fps=".len()..];
                if val != "60" && val != "30" {
                    return Err(format!("invalid --fps value '{val}' (expected 60 or 30)"));
                }
                parsed.explicit_fps = Some(val.to_owned());
            }
            "--button-prompts" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--button-prompts requires a value (<auto|3ds|xbox|ps|kb>)".to_owned())?;
                parsed.explicit_button_prompts = Some(val);
            }
            other if other.starts_with("--button-prompts=") => {
                parsed.explicit_button_prompts = Some(other["--button-prompts=".len()..].to_owned());
            }
            "--dump-textures" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--dump-textures requires an output directory".to_owned())?;
                parsed.dump_textures = Some(val);
            }
            other if other.starts_with("--dump-textures=") => {
                parsed.dump_textures = Some(other["--dump-textures=".len()..].to_owned());
            }
            "--dump-textures-scale" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--dump-textures-scale requires a value (1..8)".to_owned())?;
                let n: u32 = val
                    .parse()
                    .ok()
                    .filter(|&n| (1..=8).contains(&n))
                    .ok_or_else(|| format!("invalid --dump-textures-scale '{val}' (expected 1..8)"))?;
                parsed.dump_textures_scale = Some(n.to_string());
            }
            other if other.starts_with("--dump-textures-scale=") => {
                let val = &other["--dump-textures-scale=".len()..];
                let n: u32 = val
                    .parse()
                    .ok()
                    .filter(|&n| (1..=8).contains(&n))
                    .ok_or_else(|| format!("invalid --dump-textures-scale '{val}' (expected 1..8)"))?;
                parsed.dump_textures_scale = Some(n.to_string());
            }
            "--texture-hashes" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--texture-hashes requires an output file".to_owned())?;
                parsed.texture_hashes = Some(val);
            }
            other if other.starts_with("--texture-hashes=") => {
                parsed.texture_hashes = Some(other["--texture-hashes=".len()..].to_owned());
            }
            "--data" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--data requires a directory path".to_owned())?;
                parsed.explicit_data = Some(PathBuf::from(val));
            }
            other if other.starts_with("--data=") => {
                parsed.explicit_data = Some(PathBuf::from(&other["--data=".len()..]));
            }
            "--recompiled" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--recompiled requires a path".to_owned())?;
                parsed.explicit_recompiled = Some(PathBuf::from(val));
            }
            other if other.starts_with("--recompiled=") => {
                parsed.explicit_recompiled = Some(PathBuf::from(&other["--recompiled=".len()..]));
            }
            "--layout" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--layout requires a value".to_owned())?;
                parsed.explicit_layout = Some(val);
            }
            other if other.starts_with("--layout=") => {
                parsed.explicit_layout = Some(other["--layout=".len()..].to_owned());
            }
            "--hud" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--hud requires a value (<auto|minimap|pip|deck|hidden>)".to_owned())?;
                parsed.explicit_hud = Some(val);
            }
            other if other.starts_with("--hud=") => {
                parsed.explicit_hud = Some(other["--hud=".len()..].to_owned());
            }
            "--widescreen" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--widescreen requires a value".to_owned())?;
                parsed.explicit_widescreen = Some(val);
            }
            other if other.starts_with("--widescreen=") => {
                parsed.explicit_widescreen = Some(other["--widescreen=".len()..].to_owned());
            }
            "--interpreter" => {
                parsed.interpreter = true;
                parsed.forwarded.push(arg);
            }
            "--strict-recomp" => {
                parsed.strict_recomp = true;
            }
            "--test-pattern" => {
                parsed.test_pattern = true;
                parsed.forwarded.push(arg);
            }
            // Runtime options taking one value
            "--renderer" | "--rasterizer" | "--scale" | "--headless" | "--fast-forward"
            | "--at" | "--state-save" | "--state-load" => {
                let val = args
                    .next()
                    .ok_or_else(|| format!("{arg} requires a value"))?;
                parsed.forwarded.push(arg);
                parsed.forwarded.push(val);
            }
            other if cfg!(target_os = "macos") && other.starts_with("-psn_") => {}
            other if other.starts_with('-') => {
                parsed.forwarded.push(arg);
            }
            positional => {
                if parsed.explicit_rom.is_some() {
                    return Err(format!("unexpected extra positional argument '{positional}'"));
                }
                parsed.explicit_rom = Some(PathBuf::from(positional));
            }
        }
    }
    Ok(parsed)
}

fn validate_decode_rom(path: &Path) -> Result<ValidatedRom, String> {
    if !path.is_file() {
        return Err(format!("ROM file does not exist: {}", path.display()));
    }
    let canonical_path = clean_canonical_path(path)?;
    let title = zakuro_fs::Title::load(&canonical_path)
        .map_err(|e| format!("invalid or encrypted 3DS image '{}': {e}", canonical_path.display()))?;

    let program_id = title.program_id();
    if program_id != DECODE_PROGRAM_ID {
        return Err(format!(
            "TitleID mismatch in '{}': expected {:016X} (Digimon World Re:Digitize Decode), got {:016X}",
            canonical_path.display(),
            DECODE_PROGRAM_ID,
            program_id
        ));
    }

    let no_crypto = title.ncch.is_decrypted();
    if !no_crypto {
        return Err(format!(
            "NCCH NoCrypto flag is false in '{}' (flags={:02X?}); please supply a decrypted 3DS dump",
            canonical_path.display(),
            title.ncch.flags
        ));
    }

    title.code().map_err(|e| {
        format!(
            "ExeFS .code cannot be decompressed from '{}': {e}",
            canonical_path.display()
        )
    })?;

    Ok(ValidatedRom {
        canonical_path,
        program_id,
        product_code: title.ncch.product_code.clone(),
        no_crypto,
        version: title.ncch.version,
    })
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<u64, String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("cannot create directory '{}': {e}", dst.display()))?;
    let mut copied = 0u64;
    let entries =
        fs::read_dir(src).map_err(|e| format!("cannot read directory '{}': {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let file_type = entry.file_type().map_err(|e| e.to_string())?;
        if file_type.is_dir() {
            copied += copy_dir_recursive(&src_path, &dst_path)?;
        } else if file_type.is_file() {
            fs::copy(&src_path, &dst_path).map_err(|e| {
                format!(
                    "failed to copy '{}' -> '{}': {e}",
                    src_path.display(),
                    dst_path.display()
                )
            })?;
            copied += 1;
        }
    }
    Ok(copied)
}

fn install_patch_or_mod(patch_path: &Path, data_dir: &Path) -> Result<String, String> {
    if !patch_path.exists() {
        return Err(format!("patch/mod path not found: {}", patch_path.display()));
    }
    let mod_root = data_dir.join("mods").join(DECODE_MOD_ID_DIR);
    let exefs_dir = mod_root.join("exefs");
    let romfs_dir = mod_root.join("romfs");
    fs::create_dir_all(&exefs_dir)
        .map_err(|e| format!("cannot create '{}': {e}", exefs_dir.display()))?;
    fs::create_dir_all(&romfs_dir)
        .map_err(|e| format!("cannot create '{}': {e}", romfs_dir.display()))?;

    if patch_path.is_dir() {
        let has_layered_subdirs =
            patch_path.join("romfs").is_dir() || patch_path.join("exefs").is_dir();
        let target_dir = if has_layered_subdirs {
            &mod_root
        } else {
            &romfs_dir
        };
        let count = copy_dir_recursive(patch_path, target_dir)?;
        return Ok(format!(
            "installed {count} mod file(s) into {}",
            target_dir.display()
        ));
    }

    let file_name = patch_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default();
    let ext = patch_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let dest = if ext == "ips" {
        exefs_dir.join("code.ips")
    } else if ext == "bps" {
        exefs_dir.join("code.bps")
    } else if file_name.eq_ignore_ascii_case("code.bin") {
        exefs_dir.join("code.bin")
    } else if file_name.eq_ignore_ascii_case("exheader.bin") {
        mod_root.join("exheader.bin")
    } else {
        return Err(format!(
            "unsupported patch file '{}' (expected .ips, .bps, code.bin, exheader.bin, or a RomFS/LayeredFS directory)",
            patch_path.display()
        ));
    };

    fs::copy(patch_path, &dest).map_err(|e| {
        format!(
            "failed to copy '{}' -> '{}': {e}",
            patch_path.display(),
            dest.display()
        )
    })?;
    Ok(format!("installed patch -> {}", dest.display()))
}

fn sync_recompiled_dll(port_dir: &Path, data_dir: &Path) -> Result<Option<PathBuf>, String> {
    let src_dll = port_dir.join(DECODE_DLL_NAME);
    let dst_dll = data_dir.join(DECODE_DLL_NAME);

    if src_dll.is_file() {
        let src_meta = fs::metadata(&src_dll).map_err(|e| e.to_string())?;
        let needs_sync = match fs::metadata(&dst_dll) {
            Ok(dst_meta) => {
                let src_mtime = src_meta.modified().ok();
                let dst_mtime = dst_meta.modified().ok();
                src_meta.len() != dst_meta.len()
                    || matches!((src_mtime, dst_mtime), (Some(s), Some(d)) if s > d)
            }
            Err(_) => true,
        };
        if needs_sync {
            fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
            fs::copy(&src_dll, &dst_dll).map_err(|e| {
                format!(
                    "failed to sync '{}' -> '{}': {e}",
                    src_dll.display(),
                    dst_dll.display()
                )
            })?;
        }
    }

    if dst_dll.is_file() {
        Ok(Some(dst_dll))
    } else if src_dll.is_file() {
        Ok(Some(src_dll))
    } else {
        Ok(None)
    }
}

fn normalize_lang_choice(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--lang value cannot be empty".to_owned());
    }
    match trimmed.to_ascii_lowercase().as_str() {
        "ja" | "jp" | "jpn" | "japanese" => Ok("ja".to_owned()),
        "en" | "eng" | "english" => Ok("en".to_owned()),
        "pt" | "pt-br" | "pt_br" | "por" | "portuguese" => Ok("pt".to_owned()),
        "es" | "esp" | "spa" | "spanish" | "espanol" | "español" => Ok("es".to_owned()),
        _ => {
            let p = Path::new(trimmed);
            if p.is_file() {
                Ok(clean_canonical_path(p)?.to_string_lossy().into_owned())
            } else {
                Err(format!(
                    "unknown language or missing strings file '{trimmed}' (expected ja, en, pt, es, or path to JSON/TSV)"
                ))
            }
        }
    }
}

fn apply_language_env(lang: &str, data_dir: &Path) {
    let trimmed = lang.trim();
    if trimmed.is_empty() {
        return;
    }
    let lower = trimmed.to_ascii_lowercase();
    let strings_dir = data_dir.join("strings");

    match lower.as_str() {
        "ja" | "jp" | "jpn" | "japanese" => {
            set_process_env("DECODE_LANG", "ja");
            set_process_env("DECODE_NO_BTX_TRANSLATION", "1");
        }
        "en" | "eng" | "english" => {
            set_process_env("DECODE_LANG", "en");
            if env::var_os("DECODE_STRINGS_FILE").is_none() {
                for name in [
                    "strings_en_shared.json",
                    "strings_en.json",
                    "strings_override.json",
                ] {
                    let candidate = strings_dir.join(name);
                    if candidate
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.len() > 4)
                    {
                        set_process_env("DECODE_STRINGS_FILE", &candidate.to_string_lossy());
                        break;
                    }
                }
            }
        }
        "pt" | "pt-br" | "pt_br" | "por" | "portuguese" => {
            set_process_env("DECODE_LANG", "pt");
            if env::var_os("DECODE_STRINGS_FILE").is_none() {
                for name in [
                    "strings_pt_shared.json",
                    "strings_pt.json",
                    "strings_sample_pt_en.json",
                    "strings_override.json",
                ] {
                    let candidate = strings_dir.join(name);
                    if candidate
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.len() > 4)
                    {
                        set_process_env("DECODE_STRINGS_FILE", &candidate.to_string_lossy());
                        break;
                    }
                }
            }
        }
        "es" | "esp" | "spa" | "spanish" | "espanol" | "español" => {
            set_process_env("DECODE_LANG", "es");
            if env::var_os("DECODE_STRINGS_FILE").is_none() {
                for name in [
                    "strings_es_shared.json",
                    "strings_es.json",
                    "strings_override.json",
                ] {
                    let candidate = strings_dir.join(name);
                    if candidate
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.len() > 4)
                    {
                        set_process_env("DECODE_STRINGS_FILE", &candidate.to_string_lossy());
                        break;
                    }
                }
            }
        }
        _ => {
            let direct = PathBuf::from(trimmed);
            let resolved = if direct.is_file() {
                Some(direct)
            } else {
                let in_strings = strings_dir.join(trimmed);
                in_strings.is_file().then_some(in_strings)
            };
            if let Some(path) = resolved {
                set_process_env("DECODE_STRINGS_FILE", &path.to_string_lossy());
            }
            set_process_env("DECODE_LANG", trimmed);
        }
    }
}

fn discover_rom(
    explicit_rom: Option<&Path>,
    data_dir: &Path,
    workspace_root: &Path,
) -> Result<PathBuf, String> {
    if let Some(rom) = explicit_rom {
        if !rom.is_file() {
            return Err(format!("ROM file not found: {}", rom.display()));
        }
        return clean_canonical_path(rom);
    }

    let installed_txt = data_dir.join(INSTALLED_ROM_FILE);
    if let Ok(contents) = fs::read_to_string(&installed_txt) {
        if let Some(line) = contents.lines().map(str::trim).find(|l| !l.is_empty()) {
            let candidate = PathBuf::from(line);
            if candidate.is_file() {
                return clean_canonical_path(&candidate);
            }
        }
    }

    let default_rom = workspace_root.join(DEFAULT_ROM_NAME);
    if default_rom.is_file() {
        return clean_canonical_path(&default_rom);
    }

    if let Ok(entries) = fs::read_dir(workspace_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_rom_ext = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| ROM_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
            if is_rom_ext && path.is_file() {
                if let Ok(title) = zakuro_fs::Title::load(&path) {
                    if title.program_id() == DECODE_PROGRAM_ID && title.ncch.is_decrypted() {
                        return clean_canonical_path(&path);
                    }
                }
            }
        }
    }

    Err(format!(
        "no decrypted Digimon World Re:Digitize Decode ROM found.\n\
         Register your ROM once with:\n  \
         \"Digimon Re-Digitize Re-Code.exe\" --install \"<path-to-decrypted-Decode.3ds>\""
    ))
}

fn run_installer(
    rom_path: &Path,
    data_dir: &Path,
    port_dir: &Path,
    lang: Option<&str>,
    patches: &[PathBuf],
) -> Result<(), String> {
    let info = validate_decode_rom(rom_path)?;
    fs::create_dir_all(data_dir)
        .map_err(|e| format!("cannot create data directory '{}': {e}", data_dir.display()))?;

    let mod_root = data_dir.join("mods").join(DECODE_MOD_ID_DIR);
    fs::create_dir_all(mod_root.join("romfs"))
        .map_err(|e| format!("cannot create mods/romfs directory: {e}"))?;
    fs::create_dir_all(mod_root.join("exefs"))
        .map_err(|e| format!("cannot create mods/exefs directory: {e}"))?;

    let installed_txt = data_dir.join(INSTALLED_ROM_FILE);
    fs::write(
        &installed_txt,
        format!("{}\n", info.canonical_path.display()),
    )
    .map_err(|e| format!("failed to write '{}': {e}", installed_txt.display()))?;

    let synced_dll = sync_recompiled_dll(port_dir, data_dir)?;

    let mut patch_notes = Vec::new();
    for patch in patches {
        patch_notes.push(install_patch_or_mod(patch, data_dir)?);
    }

    let active_lang = if let Some(raw_lang) = lang {
        let normalized = normalize_lang_choice(raw_lang)?;
        let lang_file = data_dir.join(ACTIVE_LANG_FILE);
        fs::write(&lang_file, format!("{normalized}\n"))
            .map_err(|e| format!("failed to write '{}': {e}", lang_file.display()))?;
        Some(normalized)
    } else {
        fs::read_to_string(data_dir.join(ACTIVE_LANG_FILE))
            .ok()
            .and_then(|s| s.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned))
    };

    println!("Digimon Re:Digitize Re:Code installation complete:");
    println!("  ROM Path    : {}", info.canonical_path.display());
    println!(
        "  Title ID    : {:016X} ({}, v{}, NoCrypto={})",
        info.program_id, info.product_code, info.version, info.no_crypto
    );
    println!("  Data Dir    : {}", data_dir.display());
    println!("  Registry    : {}", installed_txt.display());
    match synced_dll {
        Some(dll) => println!("  Recomp DLL  : {}", dll.display()),
        None if cfg!(feature = "static-recomp") => {
            println!("  Recomp Code : statically linked into Digimon Re-Digitize Re-Code.exe");
        }
        None => println!("  Recomp DLL  : not found (interpreter fallback until built)"),
    }
    if let Some(lang_val) = active_lang {
        println!("  Language    : {lang_val}");
    }
    for note in patch_notes {
        println!("  Mod / Patch : {note}");
    }
    Ok(())
}

#[cfg(feature = "static-recomp")]
fn embedded_recompiled_code() -> zakuro::Linked {
    use std::ffi::c_void;
    use std::ptr::addr_of;

    extern "C" {
        static recomp_abi: u32;
        static recomp_generation: u32;
        static recomp_entry_count: u32;
        static recomp_entries: u8;
        static recomp_module_count: u32;
        static recomp_modules: u8;
        static recomp_origins: u8;
    }

    // SAFETY: these symbols are emitted by 3dsrecomp and statically linked by app/build.rs.
    unsafe {
        zakuro::Linked::new(
            DECODE_PROGRAM_ID,
            recomp_abi,
            addr_of!(recomp_entries) as *const c_void,
            recomp_entry_count,
            addr_of!(recomp_modules) as *const c_void,
            recomp_module_count,
        )
        .with_origins(recomp_generation, addr_of!(recomp_origins) as *const c_void)
    }
}

fn resolve_explicit_recompiled_dll(explicit: Option<&Path>) -> Option<PathBuf> {
    let path = explicit?;
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if path.is_dir() {
        let candidate = path.join(DECODE_DLL_NAME);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn resolve_linked_code(cli: &ParsedCli) -> Option<zakuro::Linked> {
    #[cfg(feature = "static-recomp")]
    {
        if !cli.interpreter && resolve_explicit_recompiled_dll(cli.explicit_recompiled.as_deref()).is_none() {
            return Some(embedded_recompiled_code());
        }
    }
    #[cfg(not(feature = "static-recomp"))]
    let _ = cli;
    None
}

fn build_runtime_args(
    cli: &ParsedCli,
    rom_path: Option<&Path>,
    data_dir: &Path,
    recompiled_path: Option<&Path>,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(rom) = rom_path {
        out.push(rom.to_string_lossy().into_owned());
    }
    out.push("--data".to_owned());
    out.push(data_dir.to_string_lossy().into_owned());

    if !cli.interpreter {
        if let Some(recomp) = recompiled_path {
            out.push("--recompiled".to_owned());
            out.push(recomp.to_string_lossy().into_owned());
        }
    }

    let layout = cli
        .explicit_layout
        .as_deref()
        .unwrap_or(if cli.vanilla { "stacked" } else { "single" });
    out.push("--layout".to_owned());
    out.push(layout.to_owned());

    if let Some(hud) = cli.explicit_hud.as_deref() {
        out.push("--hud".to_owned());
        out.push(hud.to_owned());
    }

    let widescreen = cli
        .explicit_widescreen
        .as_deref()
        .unwrap_or(if cli.vanilla { "off" } else { "16:9" });
    out.push("--widescreen".to_owned());
    out.push(widescreen.to_owned());

    let fps = cli
        .explicit_fps
        .as_deref()
        .unwrap_or(if cli.vanilla { "30" } else { "60" });
    out.push("--fps".to_owned());
    out.push(fps.to_owned());

    if cli.no_subtitles || cli.vanilla {
        out.push("--no-subtitles".to_owned());
    }
    if cli.setup {
        out.push("--setup".to_owned());
    }
    if let Some(path) = &cli.dump_setup_ui {
        out.push("--dump-setup-ui".to_owned());
        out.push(path.clone());
    }
    if let Some(bp) = &cli.explicit_button_prompts {
        out.push("--button-prompts".to_owned());
        out.push(bp.clone());
    }
    if let Some(dir) = &cli.dump_textures {
        out.push("--dump-textures".to_owned());
        out.push(dir.clone());
    }
    if let Some(scale) = &cli.dump_textures_scale {
        out.push("--dump-textures-scale".to_owned());
        out.push(scale.clone());
    }
    if let Some(hashes) = &cli.texture_hashes {
        out.push("--texture-hashes".to_owned());
        out.push(hashes.clone());
    }
    if let Some(room) = &cli.explicit_room {
        out.push("--room".to_owned());
        out.push(room.clone());
    }
    if let Some(qr) = &cli.explicit_qr {
        out.push("--qr".to_owned());
        out.push(qr.clone());
    }

    out.extend(cli.forwarded.iter().cloned());
    out
}

fn apply_recode_config_defaults(cli: &mut ParsedCli, cfg: &RecodeConfig) {
    if cli.vanilla {
        return;
    }
    if cli.explicit_rom.is_none() && !cfg.rom_path.trim().is_empty() {
        let p = PathBuf::from(cfg.rom_path.trim());
        if p.is_file() {
            cli.explicit_rom = Some(p);
        }
    }
    if cli.lang.is_none() && !cfg.language.trim().is_empty() {
        cli.lang = Some(cfg.language.trim().to_owned());
    }
    if cli.explicit_layout.is_none() && !cfg.layout.trim().is_empty() {
        cli.explicit_layout = Some(cfg.layout.trim().to_owned());
    }
    if cli.explicit_hud.is_none() && !cfg.single_screen_hud.trim().is_empty() {
        cli.explicit_hud = Some(cfg.single_screen_hud.trim().to_owned());
    }
    if cli.explicit_widescreen.is_none() && !cfg.widescreen.trim().is_empty() {
        cli.explicit_widescreen = Some(cfg.widescreen.trim().to_owned());
    }
    if cli.explicit_fps.is_none() {
        cli.explicit_fps = Some(if cfg.fps_60 { "60" } else { "30" }.to_owned());
    }
    if cli.explicit_button_prompts.is_none() && !cfg.button_prompts.trim().is_empty() {
        cli.explicit_button_prompts = Some(cfg.button_prompts.trim().to_owned());
    }
    if !cfg.cutscene_subtitles {
        cli.no_subtitles = true;
    }
    if !cli.forwarded.iter().any(|a| a == "--renderer") && !cfg.renderer.trim().is_empty() {
        cli.forwarded.push("--renderer".to_owned());
        cli.forwarded.push(cfg.renderer.trim().to_owned());
    }
    if !cli.forwarded.iter().any(|a| a == "--scale") && cfg.resolution_scale >= 1 {
        cli.forwarded.push("--scale".to_owned());
        cli.forwarded.push(cfg.resolution_scale.clamp(1, 8).to_string());
    }
    if cfg.fullscreen && !cli.forwarded.iter().any(|a| a == "--fullscreen") {
        cli.forwarded.push("--fullscreen".to_owned());
    }
    if cfg.mute && !cli.forwarded.iter().any(|a| a == "--mute") {
        cli.forwarded.push("--mute".to_owned());
    }
    if cli.explicit_qr.is_none() && !cfg.colosseum.qr_image_path.trim().is_empty() {
        cli.explicit_qr = Some(cfg.colosseum.qr_image_path.trim().to_owned());
    }
    if cli.explicit_room.is_none()
        && cfg.colosseum.online_enabled
        && !cfg.colosseum.room_host.trim().is_empty()
    {
        cli.explicit_room = Some(cfg.colosseum.room_host.trim().to_owned());
    }
}

fn apply_recode_config_env(cfg: &RecodeConfig) {
    // Respect precedence: CLI flag > explicit process env var > recode_config.json > default.
    set_process_env_if_unset("DECODE_RESOLUTION", &cfg.resolution_scale.clamp(1, 8).to_string());
    set_process_env_if_unset("DECODE_VOLUME", &format!("{:.2}", cfg.volume.clamp(0.0, 1.0)));
    set_process_env_if_unset("DECODE_MUTE", if cfg.mute { "1" } else { "0" });
    set_process_env_if_unset("DECODE_NO_TEXPACK", if cfg.mods.hd_textures_4x { "0" } else { "1" });
    set_process_env_if_unset("DECODE_MOD_REARISE", if cfg.mods.rearise_3d_models { "1" } else { "0" });

    let online_str = if cfg.colosseum.online_enabled { "1" } else { "0" };
    set_process_env_if_unset("DECODE_ONLINE", online_str);
    set_process_env_if_unset("DECODE_COLOSSEUM_ONLINE", online_str);
    if !cfg.colosseum.server_url.trim().is_empty() {
        set_process_env_if_unset("DECODE_COLOSSEUM_SERVER", cfg.colosseum.server_url.trim());
        set_process_env_if_unset("DECODE_COLOSSEUM_SERVER_URL", cfg.colosseum.server_url.trim());
    }
    if !cfg.colosseum.room_host.trim().is_empty() {
        set_process_env_if_unset("DECODE_ROOM_HOST", cfg.colosseum.room_host.trim());
        set_process_env_if_unset("DECODE_COLOSSEUM_HOST", cfg.colosseum.room_host.trim());
    }
    let sp_str = if cfg.colosseum.streetpass_sync { "1" } else { "0" };
    set_process_env_if_unset("DECODE_STREETPASS", sp_str);
    set_process_env_if_unset("DECODE_STREETPASS_SYNC", sp_str);
    if !cfg.colosseum.tamer_name.trim().is_empty() {
        set_process_env_if_unset("DECODE_TAMER_NAME", cfg.colosseum.tamer_name.trim());
    }
    if !cfg.colosseum.qr_image_path.trim().is_empty() {
        set_process_env_if_unset("DECODE_QR_IMAGE", cfg.colosseum.qr_image_path.trim());
    }
}

fn main() {
    let mut cli = match parse_cli(env::args().skip(1)) {
        Ok(cli) => cli,
        Err(err) => {
            eprintln!("Re:Code: {err}");
            eprintln!("Run '\"Digimon Re-Digitize Re-Code.exe\" --help' for usage.");
            process::exit(2);
        }
    };

    if cli.help {
        print!("{USAGE}");
        return;
    }
    if cli.version {
        println!("Digimon Re:Digitize Re:Code v{} (Standalone Native PC Port)", env!("CARGO_PKG_VERSION"));
        return;
    }

    #[cfg(windows)]
    if Path::new(r"F:\").is_dir() {
        let f_temp = Path::new(r"F:\Temp");
        if fs::create_dir_all(f_temp).is_ok() {
            set_process_env("TEMP", r"F:\Temp");
            set_process_env("TMP", r"F:\Temp");
        }
    }

    let exe_path = env::current_exe().unwrap_or_else(|_| PathBuf::from("Digimon Re-Digitize Re-Code.exe"));
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let workspace_root = resolve_workspace_root(&exe_path, &cwd);
    let port_dir = workspace_root.join("port");
    let data_dir = cli
        .explicit_data
        .clone()
        .unwrap_or_else(|| resolve_default_data_dir(&exe_path, &workspace_root));
    let data_dir = if cli.explicit_data.is_some() {
        if !embedded_data::is_dir_writable(&data_dir) {
            eprintln!("Re:Code: Cannot write to the selected profile at {}", data_dir.display());
            process::exit(1);
        }
        data_dir
    } else {
        embedded_data::ensure_writable_data_dir(&data_dir)
    };
    let is_headless_early = cli.forwarded.iter().any(|a| a == "--headless");
    let exe_dir = exe_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cwd.clone());

    let extracted_count = if embedded_data::needs_extraction(&data_dir) {
        let show_tui_bar = !is_headless_early && !cli.no_tui && tui::is_interactive_tty();
        match embedded_data::extract_if_needed(&data_dir, |done, total, rel| {
            if show_tui_bar {
                tui::render_extraction_progress(done, total, rel);
            }
        }) {
            Ok(n) => {
                if n > 0 && !show_tui_bar && !is_headless_early {
                    eprintln!(
                        "Re:Code: unpacked {n} bundled assets ({:.1} MiB) into '{}'",
                        embedded_data::embedded_payload_bytes() as f64 / (1024.0 * 1024.0),
                        data_dir.display()
                    );
                }
                n
            }
            Err(err) => {
                eprintln!("Re:Code: failed to unpack embedded runtime data: {err}");
                process::exit(1);
            }
        }
    } else {
        0
    };

    if let Some((cfg_path, cfg)) = load_recode_config(cli.config_file.as_deref(), &data_dir) {
        set_process_env("DECODE_CONFIG", &cfg_path.to_string_lossy());
        if !cli.vanilla {
            apply_recode_config_env(&cfg);
            apply_recode_config_defaults(&mut cli, &cfg);
        }
    }

    // Propagate explicit --qr / --room flags to process env as well
    if let Some(qr) = &cli.explicit_qr {
        set_process_env("DECODE_QR_IMAGE", qr);
    }
    if let Some(room) = &cli.explicit_room {
        set_process_env("DECODE_ROOM_HOST", room);
        set_process_env("DECODE_ONLINE", "1");
    }

    if let Some(install_rom) = &cli.install_rom {
        if let Err(err) = run_installer(
            install_rom,
            &data_dir,
            &port_dir,
            cli.lang.as_deref(),
            &cli.patches,
        ) {
            eprintln!("Re:Code --install failed: {err}");
            process::exit(1);
        }
        return;
    }

    if env::var_os("DECODE_WINDOW_PREFIX").is_none() && env::var_os("ZAKURO_WINDOW_PREFIX").is_none() {
        set_process_env("DECODE_WINDOW_PREFIX", "Digimon Re:Digitize Re:Code");
    }

    if let Some(dir) = &cli.dump_textures {
        set_process_env("DECODE_DUMP_TEXTURES", dir);
        set_process_env("ZAKURO_DUMP_TEXTURES", dir);
    }
    if let Some(scale) = &cli.dump_textures_scale {
        set_process_env("DECODE_DUMP_SCALE", scale);
        set_process_env("ZAKURO_DUMP_SCALE", scale);
    }
    if let Some(hashes) = &cli.texture_hashes {
        set_process_env("DECODE_TEXTURE_HASHES", hashes);
        set_process_env("ZAKURO_TEXTURE_HASHES", hashes);
    }

    if cli.vanilla {
        set_process_env("DECODE_VANILLA", "1");
        set_process_env("DECODE_FPS", "30");
        set_process_env("DECODE_NO_SUBTITLES", "1");
    } else {
        let fps = cli.explicit_fps.as_deref().unwrap_or("60");
        set_process_env("DECODE_FPS", fps);
        set_process_env("DECODE_NO_SUBTITLES", if cli.no_subtitles { "1" } else { "0" });
    }
    if cli.strict_recomp {
        set_process_env("DECODE_STRICT_NO_INTERP", "1");
    }

    if let Err(err) = fs::create_dir_all(&data_dir) {
        eprintln!(
            "Re:Code: cannot create data directory '{}': {err}",
            data_dir.display()
        );
        process::exit(1);
    }

    let effective_lang = cli.lang.clone().or_else(|| {
        fs::read_to_string(data_dir.join(ACTIVE_LANG_FILE))
            .ok()
            .and_then(|s| s.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_owned))
    });
    if let Some(lang) = &effective_lang {
        if !cli.vanilla {
            apply_language_env(lang, &data_dir);
        }
    }

    let linked_code = resolve_linked_code(&cli);
    let recompiled_path = if cli.interpreter {
        None
    } else if linked_code.is_some() {
        None
    } else if let Some(explicit) = &cli.explicit_recompiled {
        Some(resolve_explicit_recompiled_dll(Some(explicit)).unwrap_or_else(|| explicit.clone()))
    } else {
        match sync_recompiled_dll(&port_dir, &data_dir) {
            Ok(found) => found,
            Err(err) => {
                eprintln!("Re:Code: warning: {err}");
                None
            }
        }
    };

    let is_headless = cli.forwarded.iter().any(|a| a == "--headless");
    let launch_setup = cli.setup;
    let rom_path = if cli.tui {
        let existing_cfg = load_recode_config(cli.config_file.as_deref(), &data_dir)
            .map(|(_, c)| c)
            .unwrap_or_default();
        match tui::run_tui_installer(
            &exe_dir,
            &data_dir,
            existing_cfg,
            validate_decode_rom,
            extracted_count,
            embedded_data::has_embedded_payload(),
        ) {
            Ok(tui::TuiOutcome::LaunchNow { rom_path, config }) => {
                let cfg_path = cli
                    .config_file
                    .clone()
                    .unwrap_or_else(|| data_dir.join(RECODE_CONFIG_FILE));
                if let Ok(json) = serde_json::to_string_pretty(&config) {
                    let _ = fs::write(&cfg_path, format!("{json}\n"));
                    set_process_env("DECODE_CONFIG", &cfg_path.to_string_lossy());
                }
                if let Err(err) = run_installer(
                    &rom_path,
                    &data_dir,
                    &port_dir,
                    Some(&config.language),
                    &cli.patches,
                ) {
                    eprintln!("Re:Code setup failed: {err}");
                    process::exit(1);
                }
                if !cli.vanilla {
                    apply_recode_config_env(&config);
                    apply_recode_config_defaults(&mut cli, &config);
                    apply_language_env(&config.language, &data_dir);
                }
                Some(rom_path)
            }
            Ok(tui::TuiOutcome::SavedAndExit { rom_path, config }) => {
                let cfg_path = cli
                    .config_file
                    .clone()
                    .unwrap_or_else(|| data_dir.join(RECODE_CONFIG_FILE));
                if let Ok(json) = serde_json::to_string_pretty(&config) {
                    let _ = fs::write(&cfg_path, format!("{json}\n"));
                }
                if let Err(err) = run_installer(
                    &rom_path,
                    &data_dir,
                    &port_dir,
                    Some(&config.language),
                    &cli.patches,
                ) {
                    eprintln!("Re:Code setup failed: {err}");
                    process::exit(1);
                }
                return;
            }
            Ok(tui::TuiOutcome::Cancelled) => return,
            Err(err) => {
                eprintln!("Re:Code TUI error: {err}");
                process::exit(1);
            }
        }
    } else if cli.test_pattern || cli.dump_setup_ui.is_some() || cli.setup {
        None
    } else {
        match discover_rom(cli.explicit_rom.as_deref(), &data_dir, &workspace_root) {
            Ok(rom) => Some(rom),
            Err(err) if is_headless => {
                eprintln!("Re:Code: {err}");
                process::exit(1);
            }
            Err(err) => {
                // Self-contained first-run journey: launch the built-in TUI installer directly when interactive.
                if !cli.no_tui && tui::is_interactive_tty() {
                    let existing_cfg = load_recode_config(cli.config_file.as_deref(), &data_dir)
                        .map(|(_, c)| c)
                        .unwrap_or_default();
                    match tui::run_tui_installer(
                        &exe_dir,
                        &data_dir,
                        existing_cfg,
                        validate_decode_rom,
                        extracted_count,
                        embedded_data::has_embedded_payload(),
                    ) {
                        Ok(tui::TuiOutcome::LaunchNow { rom_path, config }) => {
                            let cfg_path = cli
                                .config_file
                                .clone()
                                .unwrap_or_else(|| data_dir.join(RECODE_CONFIG_FILE));
                            if let Ok(json) = serde_json::to_string_pretty(&config) {
                                let _ = fs::write(&cfg_path, format!("{json}\n"));
                                set_process_env("DECODE_CONFIG", &cfg_path.to_string_lossy());
                            }
                            if let Err(e) = run_installer(
                                &rom_path,
                                &data_dir,
                                &port_dir,
                                Some(&config.language),
                                &cli.patches,
                            ) {
                                eprintln!("Re:Code setup failed: {e}");
                                process::exit(1);
                            }
                            if !cli.vanilla {
                                apply_recode_config_env(&config);
                                apply_recode_config_defaults(&mut cli, &config);
                                apply_language_env(&config.language, &data_dir);
                            }
                            Some(rom_path)
                        }
                        Ok(tui::TuiOutcome::SavedAndExit { rom_path, config }) => {
                            let cfg_path = cli
                                .config_file
                                .clone()
                                .unwrap_or_else(|| data_dir.join(RECODE_CONFIG_FILE));
                            if let Ok(json) = serde_json::to_string_pretty(&config) {
                                let _ = fs::write(&cfg_path, format!("{json}\n"));
                            }
                            if let Err(e) = run_installer(
                                &rom_path,
                                &data_dir,
                                &port_dir,
                                Some(&config.language),
                                &cli.patches,
                            ) {
                                eprintln!("Re:Code setup failed: {e}");
                                process::exit(1);
                            }
                            return;
                        }
                        Ok(tui::TuiOutcome::Cancelled) => return,
                        Err(e) => {
                            eprintln!("Re:Code TUI error: {e}");
                            process::exit(1);
                        }
                    }
                } else {
                    let game_dir = data_dir.parent().unwrap_or(&workspace_root);
                    if try_delegate_to_revival_launcher(&exe_path, game_dir) {
                        return;
                    }
                    eprintln!("Re:Code: {err}");
                    eprintln!("Run with --tui or --install \"<path-to-rom.3ds>\" to complete setup.");
                    process::exit(1);
                }
            }
        }
    };

    let mut runtime_args = build_runtime_args(
        &cli,
        rom_path.as_deref(),
        &data_dir,
        recompiled_path.as_deref(),
    );
    if launch_setup && !runtime_args.iter().any(|a| a == "--setup") {
        runtime_args.push("--setup".to_owned());
    }
    let save_root = if cli.explicit_data.is_some() || cli.test_pattern || cli.dump_setup_ui.is_some() {
        data_dir.clone()
    } else {
        save_data::prepare(&data_dir, &exe_dir, &workspace_root, &cwd).unwrap_or_else(|err| {
            eprintln!("Re:Code: Cannot open the save folder. {err}");
            process::exit(1);
        })
    };
    zakuro::run_with_save_root(runtime_args, linked_code, None, Some(save_root));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_workspace_root_from_port_bin_exe() {
        let exe = Path::new(r"C:\ReCode\port\bin\Digimon Re-Digitize Re-Code.exe");
        let root = resolve_workspace_root(exe, Path::new(r"C:\Windows\System32"));
        assert_eq!(
            root,
            PathBuf::from(r"C:\ReCode")
        );
    }

    #[test]
    fn builds_default_and_vanilla_runtime_arguments() {
        let cli = parse_cli(["--mute", "--headless", "60"]).unwrap();
        let args = build_runtime_args(
            &cli,
            Some(Path::new("decode.3ds")),
            Path::new("port/data"),
            Some(Path::new("port/data/00040000000afc00.dll")),
        );
        assert_eq!(
            args,
            vec![
                "decode.3ds",
                "--data",
                "port/data",
                "--recompiled",
                "port/data/00040000000afc00.dll",
                "--layout",
                "single",
                "--widescreen",
                "16:9",
                "--fps",
                "60",
                "--mute",
                "--headless",
                "60",
            ]
        );

        let vanilla_cli = parse_cli(["--vanilla", "--hud", "pip"]).unwrap();
        let vanilla_args = build_runtime_args(
            &vanilla_cli,
            Some(Path::new("decode.3ds")),
            Path::new("port/data"),
            Some(Path::new("port/data/00040000000afc00.dll")),
        );
        assert!(vanilla_args.windows(2).any(|w| w == ["--widescreen", "off"]));
        assert!(vanilla_args.windows(2).any(|w| w == ["--layout", "stacked"]));
        assert!(vanilla_args.windows(2).any(|w| w == ["--hud", "pip"]));
        assert!(vanilla_args.windows(2).any(|w| w == ["--fps", "30"]));
        assert!(vanilla_args.iter().any(|a| a == "--no-subtitles"));

        let strict_cli = parse_cli([
            "--strict-recomp",
            "--button-prompts=ps",
            "--dump-textures=out",
            "--dump-textures-scale=4",
            "--texture-hashes=h.txt",
            "--headless",
            "10",
        ])
        .unwrap();
        assert!(strict_cli.strict_recomp);
        let static_args = build_runtime_args(
            &strict_cli,
            Some(Path::new("decode.3ds")),
            Path::new("port/data"),
            None,
        );
        assert!(!static_args.iter().any(|a| a == "--recompiled"));
        assert!(static_args.windows(2).any(|w| w == ["--button-prompts", "ps"]));
        assert!(static_args.windows(2).any(|w| w == ["--dump-textures", "out"]));
        assert!(static_args.windows(2).any(|w| w == ["--dump-textures-scale", "4"]));
        assert!(static_args.windows(2).any(|w| w == ["--texture-hashes", "h.txt"]));
    }

    #[cfg(feature = "static-recomp")]
    #[test]
    fn static_recomp_resolves_embedded_linked_code_unless_overridden() {
        let default_cli = parse_cli(["--headless", "1"]).unwrap();
        let linked = resolve_linked_code(&default_cli).expect("embedded Linked code");
        assert_eq!(linked.program_id(), DECODE_PROGRAM_ID);

        let interp_cli = parse_cli(["--interpreter"]).unwrap();
        assert!(resolve_linked_code(&interp_cli).is_none());

        let empty_dir = env::temp_dir().join(format!("decode-empty-recomp-{}", process::id()));
        let _ = fs::remove_dir_all(&empty_dir);
        fs::create_dir_all(&empty_dir).unwrap();
        let dir_without_dll_cli =
            parse_cli(["--recompiled", empty_dir.to_str().unwrap()]).unwrap();
        assert!(
            resolve_linked_code(&dir_without_dll_cli).is_some(),
            "directory without external DLL keeps embedded static-recomp active"
        );

        let fake_dll = empty_dir.join("custom.dll");
        fs::write(&fake_dll, b"MZ").unwrap();
        let dll_cli = parse_cli(["--recompiled", fake_dll.to_str().unwrap()]).unwrap();
        assert!(resolve_linked_code(&dll_cli).is_none());
        let _ = fs::remove_dir_all(&empty_dir);
    }

    #[test]
    fn installer_validates_title_id_and_nocrypto() {
        use zakuro_fs::testing::{ncch, write};

        let valid_rom = write(
            "decode-install-ok",
            "decode.cxi",
            &ncch(DECODE_PROGRAM_ID, Some(&[0xEA, 0xFF, 0xFF, 0xFE, 0, 0, 0, 0]), &[("test.bin", b"ok")]),
        );
        let temp_dir = env::temp_dir().join(format!("decode-install-test-{}", process::id()));
        let _ = fs::remove_dir_all(&temp_dir);
        let data_dir = temp_dir.join("data");
        let port_dir = temp_dir.join("port");
        fs::create_dir_all(&port_dir).unwrap();

        run_installer(&valid_rom, &data_dir, &port_dir, Some("en"), &[]).unwrap();
        assert!(data_dir.join(INSTALLED_ROM_FILE).is_file());
        assert_eq!(
            fs::read_to_string(data_dir.join(ACTIVE_LANG_FILE)).unwrap().trim(),
            "en"
        );

        let wrong_id_rom = write(
            "decode-install-wrong",
            "wrong.cxi",
            &ncch(0x0004_0000_0005_4000, Some(&[1; 8]), &[]),
        );
        let err = validate_decode_rom(&wrong_id_rom).unwrap_err();
        assert!(err.contains("TitleID mismatch"));

        let _ = fs::remove_file(valid_rom);
        let _ = fs::remove_file(wrong_id_rom);
        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn loads_recode_config_and_preserves_explicit_cli_overrides() {
        let temp_dir = env::temp_dir().join(format!("decode-cfg-test-{}", process::id()));
        let _ = fs::remove_dir_all(&temp_dir);
        let data_dir = temp_dir.join("data");
        fs::create_dir_all(&data_dir).unwrap();

        let mut cfg = RecodeConfig::default();
        cfg.language = "en".to_owned();
        cfg.resolution_scale = 4;
        cfg.fps_60 = false;
        cfg.mods.rearise_3d_models = true;
        cfg.colosseum.tamer_name = "Rina".to_owned();
        let cfg_path = data_dir.join(RECODE_CONFIG_FILE);
        fs::write(&cfg_path, serde_json::to_string_pretty(&cfg).unwrap()).unwrap();

        // Release layout resolves <exe_dir>/data directly when port/ does not exist
        let fake_exe = temp_dir.join("Digimon Re-Digitize Re-Code.exe");
        assert_eq!(resolve_default_data_dir(&fake_exe, &temp_dir), data_dir);

        let (_, loaded) = load_recode_config(None, &data_dir).expect("load recode_config.json");
        assert_eq!(loaded.language, "en");
        assert_eq!(loaded.resolution_scale, 4);
        assert!(loaded.mods.rearise_3d_models);

        // Explicit --lang pt on CLI overrides config's language = "en", while scale=4 comes from config
        let mut cli = parse_cli(["--lang", "pt", "--room", "lan"]).unwrap();
        apply_recode_config_defaults(&mut cli, &loaded);
        assert_eq!(cli.lang.as_deref(), Some("pt"));
        assert_eq!(cli.explicit_fps.as_deref(), Some("30"));
        assert_eq!(cli.explicit_room.as_deref(), Some("lan"));
        assert!(cli.forwarded.windows(2).any(|w| w == ["--scale", "4"]));

        // Explicit process env var DECODE_MOD_REARISE=1 must NOT be overwritten by recode_config.json = false
        let mut cfg_off = RecodeConfig::default();
        cfg_off.mods.rearise_3d_models = false;
        let prev = env::var_os("DECODE_MOD_REARISE");
        set_process_env("DECODE_MOD_REARISE", "1");
        apply_recode_config_env(&cfg_off);
        assert_eq!(env::var("DECODE_MOD_REARISE").as_deref(), Ok("1"));
        match prev {
            Some(v) => env::set_var("DECODE_MOD_REARISE", v),
            None => env::remove_var("DECODE_MOD_REARISE"),
        }

        let _ = fs::remove_dir_all(temp_dir);
    }
}
