//! Interactive Terminal UI (TUI) setup and launcher journey for
//! `Digimon Re-Digitize Re-Code.exe`.
//!
//! Uses native ANSI VT sequences + Windows Console API (`ReadConsoleInputW`) so
//! the installer ships with zero extra TUI crate dependencies and works offline
//! inside Windows Terminal, PowerShell, and `cmd.exe`. When stdin/stdout is not
//! attached to an interactive console, falls back to line-based prompts.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::{RecodeConfig, ValidatedRom};

// Authentic Re:Code palette (deep sapphire, electric cyan, solar amber)
const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const CYAN: &str = "\x1b[38;2;78;201;230m";
const AMBER: &str = "\x1b[38;2;244;178;66m";
const GREEN: &str = "\x1b[38;2;74;210;149m";
const RED: &str = "\x1b[38;2;239;95;95m";
const WHITE: &str = "\x1b[38;2;243;247;252m";
const MUTED: &str = "\x1b[38;2;155;176;201m";
const BG_SEL: &str = "\x1b[48;2;22;36;56m";

const ALT_ENTER: &str = "\x1b[?1049h\x1b[?25l";
const ALT_LEAVE: &str = "\x1b[?25h\x1b[?1049l";
const CLEAR: &str = "\x1b[2J\x1b[H";

const BOX_W: usize = 80;

#[derive(Debug, Clone)]
pub enum TuiOutcome {
    LaunchNow { rom_path: PathBuf, config: RecodeConfig },
    SavedAndExit { rom_path: PathBuf, config: RecodeConfig },
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Key {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Esc,
    Tab,
    Backspace,
    Char(char),
}

#[cfg(windows)]
mod console {
    use std::io;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, ReadConsoleInputW, SetConsoleMode,
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, INPUT_RECORD, KEY_EVENT, STD_INPUT_HANDLE,
        STD_OUTPUT_HANDLE,
    };

    const VK_BACK: u16 = 0x08;
    const VK_TAB: u16 = 0x09;
    const VK_RETURN: u16 = 0x0D;
    const VK_ESCAPE: u16 = 0x1B;
    const VK_LEFT: u16 = 0x25;
    const VK_UP: u16 = 0x26;
    const VK_RIGHT: u16 = 0x27;
    const VK_DOWN: u16 = 0x28;

    pub fn is_interactive_tty() -> bool {
        unsafe {
            let hin = GetStdHandle(STD_INPUT_HANDLE);
            let hout = GetStdHandle(STD_OUTPUT_HANDLE);
            if hin.is_null() || hin == INVALID_HANDLE_VALUE || hout.is_null() || hout == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut mode_in = 0u32;
            let mut mode_out = 0u32;
            GetConsoleMode(hin, &mut mode_in) != 0 && GetConsoleMode(hout, &mut mode_out) != 0
        }
    }

    pub struct RawConsoleGuard {
        orig_out: u32,
        orig_in: u32,
    }

    impl RawConsoleGuard {
        pub fn enter() -> Option<Self> {
            unsafe {
                let hin = GetStdHandle(STD_INPUT_HANDLE);
                let hout = GetStdHandle(STD_OUTPUT_HANDLE);
                if hin.is_null() || hin == INVALID_HANDLE_VALUE || hout.is_null() || hout == INVALID_HANDLE_VALUE {
                    return None;
                }
                let mut orig_in = 0u32;
                let mut orig_out = 0u32;
                if GetConsoleMode(hin, &mut orig_in) == 0 || GetConsoleMode(hout, &mut orig_out) == 0 {
                    return None;
                }
                // Enable VT output sequences while reading raw key events directly.
                let new_out = orig_out | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
                if SetConsoleMode(hout, new_out) == 0 {
                    return None;
                }
                let _ = SetConsoleMode(hin, 0x0080); // ENABLE_EXTENDED_FLAGS (disable QuickEdit freeze)
                Some(Self { orig_out, orig_in })
            }
        }
    }

    impl Drop for RawConsoleGuard {
        fn drop(&mut self) {
            unsafe {
                let hin = GetStdHandle(STD_INPUT_HANDLE);
                let hout = GetStdHandle(STD_OUTPUT_HANDLE);
                let _ = SetConsoleMode(hout, self.orig_out);
                let _ = SetConsoleMode(hin, self.orig_in);
            }
        }
    }

    pub fn read_key() -> io::Result<super::Key> {
        unsafe {
            let hin = GetStdHandle(STD_INPUT_HANDLE);
            let mut rec: INPUT_RECORD = std::mem::zeroed();
            let mut read = 0u32;
            loop {
                if ReadConsoleInputW(hin, &mut rec, 1, &mut read) == 0 {
                    return Err(io::Error::last_os_error());
                }
                if read == 0 || rec.EventType != KEY_EVENT as u16 {
                    continue;
                }
                let ke = rec.Event.KeyEvent;
                if ke.bKeyDown == 0 {
                    continue;
                }
                let vk = ke.wVirtualKeyCode;
                let ch = ke.uChar.UnicodeChar;
                match vk {
                    VK_UP => return Ok(super::Key::Up),
                    VK_DOWN => return Ok(super::Key::Down),
                    VK_LEFT => return Ok(super::Key::Left),
                    VK_RIGHT => return Ok(super::Key::Right),
                    VK_RETURN => return Ok(super::Key::Enter),
                    VK_ESCAPE => return Ok(super::Key::Esc),
                    VK_TAB => return Ok(super::Key::Tab),
                    VK_BACK => return Ok(super::Key::Backspace),
                    _ => {
                        if ch >= 0x20 {
                            if let Some(c) = char::from_u32(ch as u32) {
                                return Ok(super::Key::Char(c));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod console {
    use std::io::{self, IsTerminal};
    pub fn is_interactive_tty() -> bool {
        io::stdin().is_terminal() && io::stdout().is_terminal()
    }
    pub struct RawConsoleGuard;
    impl RawConsoleGuard {
        pub fn enter() -> Option<Self> {
            None
        }
    }
    pub fn read_key() -> io::Result<super::Key> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "raw tty unsupported"))
    }
}

pub fn is_interactive_tty() -> bool {
    console::is_interactive_tty()
}

fn visible_len(text: &str) -> usize {
    let mut visible = 0usize;
    let mut in_esc = false;
    for ch in text.chars() {
        if in_esc {
            if ch == 'm' {
                in_esc = false;
            }
        } else if ch == '\x1b' {
            in_esc = true;
        } else {
            visible += 1;
        }
    }
    visible
}

fn pad_visible(text: &str, width: usize) -> String {
    let visible = visible_len(text);
    if visible >= width {
        text.to_owned()
    } else {
        format!("{text}{}", " ".repeat(width - visible))
    }
}

fn truncate_middle(s: &str, max_len: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_len {
        return s.to_owned();
    }
    if max_len < 7 {
        return chars[..max_len].iter().collect();
    }
    let keep_left = (max_len - 3) / 2;
    let keep_right = max_len - 3 - keep_left;
    let left: String = chars[..keep_left].iter().collect();
    let right: String = chars[chars.len() - keep_right..].iter().collect();
    format!("{left}...{right}")
}

fn sel_bar(text: &str, color: &str) -> String {
    let inner = pad_visible(text, BOX_W - 2);
    format!("{BG_SEL}{color}{inner}{RESET}")
}
fn box_top() -> String {
    format!("{CYAN}╭{}╮{RESET}", "─".repeat(BOX_W))
}

fn box_sep() -> String {
    format!("{CYAN}├{}┤{RESET}", "─".repeat(BOX_W))
}

fn box_bot() -> String {
    format!("{CYAN}╰{}╯{RESET}", "─".repeat(BOX_W))
}

fn box_line(content: &str) -> String {
    format!("{CYAN}│{RESET} {} {CYAN}│{RESET}", pad_visible(content, BOX_W - 2))
}

fn render_header(step: usize, total: usize, subtitle: &str) -> String {
    let mut out = String::new();
    out.push_str(&box_top());
    out.push('\n');
    let title = format!("{BOLD}{WHITE}DIGIMON RE:DIGITIZE {AMBER}RE:CODE{RESET}");
    let badge = format!("{MUTED}Step {step}/{total}  ·  v{}{RESET}", env!("CARGO_PKG_VERSION"));
    let gap = (BOX_W - 2).saturating_sub(visible_len(&title) + visible_len(&badge));
    out.push_str(&box_line(&format!("{title}{}{badge}", " ".repeat(gap))));
    out.push_str(&format!("\n{}\n", box_line(&format!("{DIM}{MUTED}{subtitle}{RESET}"))));
    out.push_str(&box_sep());
    out.push('\n');
    out
}

fn render_footer(hint: &str) -> String {
    let mut out = String::new();
    out.push_str(&box_sep());
    out.push('\n');
    out.push_str(&box_line(&format!("{MUTED}{hint}{RESET}")));
    out.push('\n');
    out.push_str(&box_bot());
    out.push('\n');
    out
}

fn render_progress_bar(done: usize, total: usize, width: usize) -> String {
    let pct = if total == 0 { 100 } else { (done * 100) / total };
    let filled = if total == 0 { width } else { (done * width) / total };
    let empty = width.saturating_sub(filled);
    format!(
        "{CYAN}{}{MUTED}{}{RESET} {WHITE}{pct:3}%{RESET}",
        "█".repeat(filled),
        "░".repeat(empty)
    )
}

fn scan_candidate_roms(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_rom = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "3ds" | "cci" | "cxi" | "cia"));
            if is_rom && !found.contains(&path) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

fn clean_input_path(raw: &str) -> String {
    raw.trim().trim_matches('"').trim_matches('\'').to_owned()
}

pub fn render_extraction_progress(done: usize, total: usize, rel_path: &str) {
    let bar = render_progress_bar(done, total, 38);
    let short_name = truncate_middle(rel_path, 48);
    let mut buf = String::new();
    buf.push_str(CLEAR);
    buf.push_str(&render_header(1, 4, "Preparing embedded runtime assets"));
    buf.push_str(&format!("{}\n", box_line("")));
    buf.push_str(&format!("{}\n", box_line(&format!("{WHITE}Unpacking self-contained data payload into local data folder...{RESET}"))));
    buf.push_str(&format!("{}\n", box_line("")));
    buf.push_str(&format!("{}\n", box_line(&format!("  {bar}  ({done}/{total})"))));
    buf.push_str(&format!("{}\n", box_line(&format!("  {DIM}{MUTED}{short_name}{RESET}"))));
    buf.push_str(&format!("{}\n", box_line("")));
    buf.push_str(&render_footer("Please wait... this only runs once per version."));
    let _ = write!(io::stdout(), "{buf}");
    let _ = io::stdout().flush();
}

struct SettingItem {
    label: &'static str,
    kind: SettingKind,
}

enum SettingKind {
    Lang,
    Layout,
    Widescreen,
    Fps,
    Scale,
    Prompts,
    Subtitles,
    HdTextures,
    Online,
    TamerName,
}

const SETTING_ITEMS: [SettingItem; 10] = [
    SettingItem { label: "Language", kind: SettingKind::Lang },
    SettingItem { label: "Screen Layout", kind: SettingKind::Layout },
    SettingItem { label: "Aspect Ratio", kind: SettingKind::Widescreen },
    SettingItem { label: "Frame Rate", kind: SettingKind::Fps },
    SettingItem { label: "Resolution Scale", kind: SettingKind::Scale },
    SettingItem { label: "Button Prompts", kind: SettingKind::Prompts },
    SettingItem { label: "Cutscene Subtitles", kind: SettingKind::Subtitles },
    SettingItem { label: "4x HD Textures", kind: SettingKind::HdTextures },
    SettingItem { label: "Online Colosseum", kind: SettingKind::Online },
    SettingItem { label: "Tamer Name", kind: SettingKind::TamerName },
];

fn cycle_str(current: &str, values: &[&str], forward: bool) -> String {
    let idx = values.iter().position(|v| *v == current).unwrap_or(0);
    let next = if forward {
        (idx + 1) % values.len()
    } else {
        (idx + values.len() - 1) % values.len()
    };
    values[next].to_owned()
}

fn format_setting_value(cfg: &RecodeConfig, kind: &SettingKind) -> String {
    match kind {
        SettingKind::Lang => match cfg.language.as_str() {
            "pt" => "PT-BR (Portugues)".to_owned(),
            "es" => "ES (Espanol)".to_owned(),
            "ja" => "JP (Original)".to_owned(),
            _ => "EN (English)".to_owned(),
        },
        SettingKind::Layout => match cfg.layout.as_str() {
            "single" => "Single-Screen Smart HUD".to_owned(),
            "large_top" => "Large Top".to_owned(),
            "side_by_side" => "Side by Side".to_owned(),
            "stacked" => "Stacked (Classic)".to_owned(),
            "top_only" => "Top Only".to_owned(),
            "bottom_only" => "Bottom Only".to_owned(),
            other => other.to_owned(),
        },
        SettingKind::Widescreen => match cfg.widescreen.as_str() {
            "21:9" => "21:9 Hor+ Ultrawide".to_owned(),
            "off" => "5:3 Original 3DS".to_owned(),
            _ => "16:9 Hor+ Widescreen".to_owned(),
        },
        SettingKind::Fps => {
            if cfg.fps_60 { "60 FPS (F3 toggles 30)".to_owned() } else { "30 FPS (Original)".to_owned() }
        }
        SettingKind::Scale => format!("{}x Internal", cfg.resolution_scale.clamp(1, 4)),
        SettingKind::Prompts => match cfg.button_prompts.as_str() {
            "xbox" => "Xbox".to_owned(),
            "ps" => "PlayStation".to_owned(),
            "kb" => "Keyboard / Mouse".to_owned(),
            "3ds" => "3DS".to_owned(),
            _ => "Auto-detect".to_owned(),
        },
        SettingKind::Subtitles => if cfg.cutscene_subtitles { "Enabled".to_owned() } else { "Disabled".to_owned() },
        SettingKind::HdTextures => if cfg.mods.hd_textures_4x { "Enabled".to_owned() } else { "Disabled".to_owned() },
        SettingKind::Online => if cfg.colosseum.online_enabled { "Enabled".to_owned() } else { "Offline".to_owned() },
        SettingKind::TamerName => cfg.colosseum.tamer_name.clone(),
    }
}

fn step_setting(cfg: &mut RecodeConfig, kind: &SettingKind, forward: bool) {
    match kind {
        SettingKind::Lang => cfg.language = cycle_str(&cfg.language, &["en", "pt", "es", "ja"], forward),
        SettingKind::Layout => {
            cfg.layout = cycle_str(
                &cfg.layout,
                &["single", "large_top", "side_by_side", "stacked", "top_only", "bottom_only"],
                forward,
            );
        }
        SettingKind::Widescreen => cfg.widescreen = cycle_str(&cfg.widescreen, &["16:9", "21:9", "off"], forward),
        SettingKind::Fps => cfg.fps_60 = !cfg.fps_60,
        SettingKind::Scale => {
            let cur = cfg.resolution_scale.clamp(1, 4);
            cfg.resolution_scale = if forward { (cur % 4) + 1 } else { ((cur + 2) % 4) + 1 };
        }
        SettingKind::Prompts => {
            cfg.button_prompts = cycle_str(&cfg.button_prompts, &["auto", "xbox", "ps", "kb", "3ds"], forward);
        }
        SettingKind::Subtitles => cfg.cutscene_subtitles = !cfg.cutscene_subtitles,
        SettingKind::HdTextures => cfg.mods.hd_textures_4x = !cfg.mods.hd_textures_4x,
        SettingKind::Online => {
            cfg.colosseum.online_enabled = !cfg.colosseum.online_enabled;
            cfg.colosseum.streetpass_sync = cfg.colosseum.online_enabled;
        }
        SettingKind::TamerName => {}
    }
}

pub fn run_tui_installer<F>(
    exe_dir: &Path,
    data_dir: &Path,
    mut cfg: RecodeConfig,
    validate_rom: F,
    extracted_count: usize,
    has_embedded: bool,
) -> Result<TuiOutcome, String>
where
    F: Fn(&Path) -> Result<ValidatedRom, String>,
{
    let Some(_guard) = console::RawConsoleGuard::enter() else {
        return run_plain_fallback(exe_dir, data_dir, cfg, validate_rom);
    };

    let mut stdout = io::stdout();
    let _ = write!(stdout, "{ALT_ENTER}");
    let _ = stdout.flush();

    let result = (|| -> Result<TuiOutcome, String> {
        let cwd = std::env::current_dir().unwrap_or_else(|_| exe_dir.to_path_buf());
        let candidates = scan_candidate_roms(&[exe_dir.to_path_buf(), cwd]);

        // Step 1: Welcome
        loop {
            let mut s = String::new();
            s.push_str(CLEAR);
            s.push_str(&render_header(1, 4, "Self-contained setup wizard  ·  Native Windows x86_64"));
            s.push_str(&format!("{}\n", box_line("")));
            s.push_str(&format!("{}\n", box_line(&format!("{BOLD}{WHITE}Welcome to Digimon Re:Digitize Re:Code{RESET}"))));
            s.push_str(&format!("{}\n", box_line(&format!("{MUTED}Pure ahead-of-time native runtime with zero sidecar dependencies.{RESET}"))));
            s.push_str(&format!("{}\n", box_line("")));
            let payload_line = if extracted_count > 0 {
                format!("{GREEN}[OK]{RESET} Extracted {extracted_count} bundled assets into data folder.")
            } else if has_embedded {
                format!("{GREEN}[OK]{RESET} Bundled runtime assets already ready in data folder.")
            } else {
                format!("{CYAN}[INFO]{RESET} Using local data folder directly.")
            };
            s.push_str(&format!("{}\n", box_line(&payload_line)));
            s.push_str(&format!("{}\n", box_line(&format!("{MUTED}Data folder: {WHITE}{}{RESET}", truncate_middle(&data_dir.display().to_string(), 56)))));
            s.push_str(&format!("{}\n", box_line("")));
            s.push_str(&format!("{}\n", box_line(&format!("{MUTED}You will need your own decrypted Japanese {WHITE}.3ds / .cci / .cxi{MUTED} ROM:{RESET}"))));
            s.push_str(&format!("{}\n", box_line(&format!("{MUTED}  Title ID: {WHITE}00040000000AFC00{MUTED}  (CTR-P-ADJJ, NoCrypto=true){RESET}"))));
            s.push_str(&format!("{}\n", box_line("")));
            s.push_str(&format!("{}\n", box_line(&sel_bar("  > Continue to ROM Selection", AMBER))));
            s.push_str(&format!("{}\n", box_line("")));
            s.push_str(&render_footer("Enter: Continue   ·   Esc: Exit"));
            let _ = write!(stdout, "{s}");
            let _ = stdout.flush();

            match console::read_key().map_err(|e| e.to_string())? {
                Key::Enter => break,
                Key::Esc => return Ok(TuiOutcome::Cancelled),
                _ => {}
            }
        }

        // Step 2: ROM Selection & live validation
        let mut rom_input = if !cfg.rom_path.trim().is_empty() {
            cfg.rom_path.clone()
        } else {
            candidates
                .first()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        };
        let mut sel_idx = 0usize;
        let mut typing_mode = candidates.is_empty();
        let mut rom_error: Option<String> = None;
        let validated_rom: ValidatedRom;

        loop {
            let mut s = String::new();
            s.push_str(CLEAR);
            s.push_str(&render_header(2, 4, "Select and verify your decrypted .3ds ROM image"));
            s.push_str(&format!("{}\n", box_line("")));

            if !candidates.is_empty() {
                s.push_str(&format!("{}\n", box_line(&format!("{WHITE}Detected ROM images:{RESET}"))));
                for (i, c) in candidates.iter().take(5).enumerate() {
                    let active = !typing_mode && sel_idx == i;
                    let prefix = if active { ">" } else { " " };
                    let label = truncate_middle(&c.file_name().unwrap_or_default().to_string_lossy(), 62);
                    let line = if active {
                        sel_bar(&format!(" {prefix} {label}"), AMBER)
                    } else {
                        format!("{MUTED} {prefix} {label}{RESET}")
                    };
                    s.push_str(&format!("{}\n", box_line(&line)));
                }
                let custom_active = !typing_mode && sel_idx == candidates.len().min(5);
                let cline = if custom_active {
                    sel_bar(" > Enter or paste a custom ROM path...", AMBER)
                } else {
                    format!("{MUTED}   Enter or paste a custom ROM path...{RESET}")
                };
                s.push_str(&format!("{}\n", box_line(&cline)));
                s.push_str(&format!("{}\n", box_line("")));
            }

            let box_title = if typing_mode {
                format!("{AMBER}ROM Path (type, paste, or drag-and-drop, then Enter):{RESET}")
            } else {
                format!("{MUTED}Selected ROM Path:{RESET}")
            };
            s.push_str(&format!("{}\n", box_line(&box_title)));
            let disp_path = truncate_middle(&rom_input, BOX_W - 6);
            let cursor = if typing_mode { "_" } else { "" };
            s.push_str(&format!("{}\n", box_line(&sel_bar(&format!(" {disp_path}{cursor}"), WHITE))));

            if let Some(err) = &rom_error {
                s.push_str(&format!("{}\n", box_line("")));
                s.push_str(&format!("{}\n", box_line(&format!("{RED}[ERR] {}{RESET}", truncate_middle(err, 64)))));
            } else {
                s.push_str(&format!("{}\n", box_line("")));
                s.push_str(&format!("{}\n", box_line(&format!("{DIM}{MUTED}Validation checks container header, Title ID, and NoCrypto flag.{RESET}"))));
            }
            s.push_str(&format!("{}\n", box_line("")));
            let footer = if typing_mode {
                "Type/Paste path  ·  Enter: Validate & Next  ·  Tab: List  ·  Esc: Exit"
            } else {
                "Up/Down: Choose  ·  Enter: Validate & Next  ·  Tab: Edit path  ·  Esc: Exit"
            };
            s.push_str(&render_footer(footer));
            let _ = write!(stdout, "{s}");
            let _ = stdout.flush();

            match console::read_key().map_err(|e| e.to_string())? {
                Key::Esc => return Ok(TuiOutcome::Cancelled),
                Key::Tab => {
                    if !candidates.is_empty() {
                        typing_mode = !typing_mode;
                        rom_error = None;
                    }
                }
                Key::Up if !typing_mode && !candidates.is_empty() => {
                    let count = candidates.len().min(5) + 1;
                    sel_idx = (sel_idx + count - 1) % count;
                    if sel_idx < candidates.len().min(5) {
                        rom_input = candidates[sel_idx].display().to_string();
                    }
                    rom_error = None;
                }
                Key::Down if !typing_mode && !candidates.is_empty() => {
                    let count = candidates.len().min(5) + 1;
                    sel_idx = (sel_idx + 1) % count;
                    if sel_idx < candidates.len().min(5) {
                        rom_input = candidates[sel_idx].display().to_string();
                    }
                    rom_error = None;
                }
                Key::Backspace if typing_mode => {
                    rom_input.pop();
                    rom_error = None;
                }
                Key::Char(c) if typing_mode => {
                    rom_input.push(c);
                    rom_error = None;
                }
                Key::Enter => {
                    if !typing_mode && sel_idx == candidates.len().min(5) && !candidates.is_empty() {
                        typing_mode = true;
                        rom_error = None;
                        continue;
                    }
                    let cleaned = clean_input_path(&rom_input);
                    if cleaned.is_empty() {
                        rom_error = Some("Please provide a path to your decrypted .3ds ROM.".to_owned());
                        continue;
                    }
                    match validate_rom(Path::new(&cleaned)) {
                        Ok(info) => {
                            cfg.rom_path = info.canonical_path.display().to_string();
                            validated_rom = info;
                            break;
                        }
                        Err(e) => {
                            rom_error = Some(e);
                        }
                    }
                }
                _ => {}
            }
        }

        // Step 3: Preferences
        let mut idx = 0usize;
        let mut editing_tamer = false;
        loop {
            let mut s = String::new();
            s.push_str(CLEAR);
            s.push_str(&render_header(3, 4, "Configure display, language, and online preferences"));
            s.push_str(&format!("{}\n", box_line("")));
            for (i, item) in SETTING_ITEMS.iter().enumerate() {
                let active = i == idx;
                let val = format_setting_value(&cfg, &item.kind);
                let val_disp = if editing_tamer && matches!(item.kind, SettingKind::TamerName) {
                    format!("{val}_")
                } else {
                    val
                };
                let line = if active {
                    sel_bar(
                        &format!(" > {:<22}< {:<44} >", item.label, truncate_middle(&val_disp, 42)),
                        AMBER,
                    )
                } else {
                    format!(
                        "{MUTED}   {:<22}{WHITE}{:<46}{RESET}",
                        item.label,
                        truncate_middle(&val_disp, 44)
                    )
                };
                s.push_str(&format!("{}\n", box_line(&line)));
            }
            let cont_active = idx == SETTING_ITEMS.len();
            s.push_str(&format!("{}\n", box_line("")));
            let btn = if cont_active {
                sel_bar(" > Review Summary & Finish", GREEN)
            } else {
                format!("{MUTED}   Review Summary & Finish{RESET}")
            };
            s.push_str(&format!("{}\n", box_line(&btn)));
            s.push_str(&format!("{}\n", box_line("")));
            let hint = if editing_tamer {
                "Type Tamer Name  ·  Enter: Done editing  ·  Esc: Cancel"
            } else {
                "Up/Down: Move  ·  Left/Right or Space: Change  ·  Enter: Next  ·  Esc: Exit"
            };
            s.push_str(&render_footer(hint));
            let _ = write!(stdout, "{s}");
            let _ = stdout.flush();

            match console::read_key().map_err(|e| e.to_string())? {
                Key::Esc => {
                    if editing_tamer {
                        editing_tamer = false;
                    } else {
                        return Ok(TuiOutcome::Cancelled);
                    }
                }
                Key::Backspace if editing_tamer => {
                    cfg.colosseum.tamer_name.pop();
                }
                Key::Char(c) if editing_tamer => {
                    if cfg.colosseum.tamer_name.len() < 16 && !c.is_control() {
                        cfg.colosseum.tamer_name.push(c);
                    }
                }
                Key::Enter if editing_tamer => {
                    if cfg.colosseum.tamer_name.trim().is_empty() {
                        cfg.colosseum.tamer_name = "Taiga".to_owned();
                    }
                    editing_tamer = false;
                }
                Key::Up if !editing_tamer => {
                    let count = SETTING_ITEMS.len() + 1;
                    idx = (idx + count - 1) % count;
                }
                Key::Down if !editing_tamer => {
                    let count = SETTING_ITEMS.len() + 1;
                    idx = (idx + 1) % count;
                }
                Key::Left if !editing_tamer && idx < SETTING_ITEMS.len() => {
                    step_setting(&mut cfg, &SETTING_ITEMS[idx].kind, false);
                }
                Key::Right if !editing_tamer && idx < SETTING_ITEMS.len() => {
                    step_setting(&mut cfg, &SETTING_ITEMS[idx].kind, true);
                }
                Key::Char(' ') if !editing_tamer && idx < SETTING_ITEMS.len() => {
                    if matches!(SETTING_ITEMS[idx].kind, SettingKind::TamerName) {
                        editing_tamer = true;
                    } else {
                        step_setting(&mut cfg, &SETTING_ITEMS[idx].kind, true);
                    }
                }
                Key::Enter if !editing_tamer => {
                    if idx == SETTING_ITEMS.len() {
                        break;
                    } else if matches!(SETTING_ITEMS[idx].kind, SettingKind::TamerName) {
                        editing_tamer = true;
                    } else {
                        step_setting(&mut cfg, &SETTING_ITEMS[idx].kind, true);
                    }
                }
                _ => {}
            }
        }

        // Step 4: Summary & action choice
        let mut choice = 0usize; // 0 = Launch Now, 1 = Save & Exit
        loop {
            let mut s = String::new();
            s.push_str(CLEAR);
            s.push_str(&render_header(4, 4, "Ready to save configuration and launch"));
            s.push_str(&format!("{}\n", box_line("")));
            s.push_str(&format!(
                "{}\n",
                box_line(&format!(
                    "{GREEN}[OK]{RESET} {WHITE}{:<52}{RESET}",
                    truncate_middle(&validated_rom.canonical_path.display().to_string(), 52)
                ))
            ));
            s.push_str(&format!(
                "{}\n",
                box_line(&format!(
                    "{MUTED}     Title ID: {WHITE}{:016X}{MUTED}  ·  {}  ·  v{}  ·  NoCrypto={}{RESET}",
                    validated_rom.program_id,
                    validated_rom.product_code,
                    validated_rom.version,
                    validated_rom.no_crypto
                ))
            ));
            s.push_str(&format!("{}\n", box_line("")));
            s.push_str(&format!(
                "{}\n",
                box_line(&format!(
                    "{MUTED}  Language : {WHITE}{:<18}{MUTED} Layout  : {WHITE}{}{RESET}",
                    cfg.language.to_uppercase(),
                    cfg.layout
                ))
            ));
            s.push_str(&format!(
                "{}\n",
                box_line(&format!(
                    "{MUTED}  Display  : {WHITE}{:<18}{MUTED} FPS/Scl : {WHITE}{} / {}x{RESET}",
                    cfg.widescreen,
                    if cfg.fps_60 { "60" } else { "30" },
                    cfg.resolution_scale
                ))
            ));
            s.push_str(&format!(
                "{}\n",
                box_line(&format!(
                    "{MUTED}  Prompts  : {WHITE}{:<18}{MUTED} HD Tex  : {WHITE}{}{RESET}",
                    cfg.button_prompts,
                    if cfg.mods.hd_textures_4x { "ON" } else { "OFF" }
                ))
            ));
            s.push_str(&format!(
                "{}\n",
                box_line(&format!(
                    "{MUTED}  Online   : {WHITE}{:<18}{MUTED} Tamer   : {WHITE}{}{RESET}",
                    if cfg.colosseum.online_enabled { "ON" } else { "OFF" },
                    cfg.colosseum.tamer_name
                ))
            ));
            s.push_str(&format!("{}\n", box_line("")));
            let b0 = if choice == 0 {
                sel_bar(" > Save & Launch Game Now", GREEN)
            } else {
                format!("{MUTED}   Save & Launch Game Now{RESET}")
            };
            let b1 = if choice == 1 {
                sel_bar(" > Save Configuration & Exit", AMBER)
            } else {
                format!("{MUTED}   Save Configuration & Exit{RESET}")
            };
            s.push_str(&format!("{}\n", box_line(&b0)));
            s.push_str(&format!("{}\n", box_line(&b1)));
            s.push_str(&format!("{}\n", box_line("")));
            s.push_str(&render_footer("Up/Down: Choose  ·  Enter: Confirm  ·  Esc: Cancel"));
            let _ = write!(stdout, "{s}");
            let _ = stdout.flush();

            match console::read_key().map_err(|e| e.to_string())? {
                Key::Up | Key::Down | Key::Tab => choice = 1 - choice,
                Key::Esc => return Ok(TuiOutcome::Cancelled),
                Key::Enter => {
                    return Ok(if choice == 0 {
                        TuiOutcome::LaunchNow {
                            rom_path: validated_rom.canonical_path,
                            config: cfg,
                        }
                    } else {
                        TuiOutcome::SavedAndExit {
                            rom_path: validated_rom.canonical_path,
                            config: cfg,
                        }
                    });
                }
                _ => {}
            }
        }
    })();

    let _ = write!(stdout, "{ALT_LEAVE}");
    let _ = stdout.flush();
    result
}

fn run_plain_fallback<F>(
    exe_dir: &Path,
    _data_dir: &Path,
    mut cfg: RecodeConfig,
    validate_rom: F,
) -> Result<TuiOutcome, String>
where
    F: Fn(&Path) -> Result<ValidatedRom, String>,
{
    println!("=== Digimon Re:Digitize Re:Code Setup ===");
    println!("Executable directory: {}", exe_dir.display());
    print!("Path to decrypted .3ds/.cci/.cxi ROM: ");
    let _ = io::stdout().flush();
    let mut line = String::new();
    io::stdin().read_line(&mut line).map_err(|e| e.to_string())?;
    let cleaned = clean_input_path(&line);
    if cleaned.is_empty() {
        return Ok(TuiOutcome::Cancelled);
    }
    let info = validate_rom(Path::new(&cleaned))?;
    cfg.rom_path = info.canonical_path.display().to_string();
    Ok(TuiOutcome::LaunchNow {
        rom_path: info.canonical_path,
        config: cfg,
    })
}
