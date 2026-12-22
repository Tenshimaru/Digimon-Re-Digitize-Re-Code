//! command line parsing

use zakuro_gpu::RendererKind;

use crate::settings::{ButtonPromptMode, Screens, TopShape};
use crate::single_screen::SingleScreenMode;

#[derive(Debug, Clone)]
pub struct Options {
    /// the game to start, none to open the library
    pub rom: Option<String>,
    /// the settings' choice when not given
    pub renderer: Option<RendererKind>,
    /// window scale relative to the console's 400x480 combined screens, the settings' when not given
    pub scale: Option<u32>,
    /// screen layout override on startup
    pub layout: Option<Screens>,
    /// single-screen HUD mode override on startup
    pub hud: Option<SingleScreenMode>,
    /// top screen aspect ratio override on startup
    pub widescreen: Option<TopShape>,
    /// run w/o a window for this many frames, then report
    pub headless: Option<u64>,
    pub profile: bool,
    pub new3ds: bool,
    /// skip loading a ROM entirely and just paint both screens solid colors
    pub test_pattern: bool,
    /// a library of recompiled code for the title, or a directory of them
    pub recompiled: Option<String>,
    /// draw on the host GPU instead of in software, the settings' choice when not given
    pub hardware_rasterizer: Option<bool>,
    /// where saves live, instead of the usual place
    pub data: Option<String>,
    /// interpret everything, whatever recompiled code there is
    pub interpreter: bool,
    /// play no sound (shh)
    pub mute: bool,
    /// start in full screen, like F11
    pub fullscreen: bool,
    /// where the window opens, so full screen lands on that screen
    pub at: Option<(i32, i32)>,
    /// pads only play while the window's in front, so a front end can show its own window on top
    pub focus_pad: bool,
    /// fast forward at most this many times the console's speed, no cap when none
    pub fast_forward: Option<u32>,
    /// after a headless run, save the state to this file
    pub state_save: Option<String>,
    /// start the game from this state, booting as usual when it won't load
    pub state_load: Option<String>,
    /// force-open the graphical First-Run ROM and settings setup view
    pub setup: bool,
    /// render the First-Run Setup UI offscreen to a PNG file and exit immediately
    pub dump_setup_ui: Option<String>,
    /// target frame rate override for Decode (60 or 30)
    pub fps: Option<u32>,
    /// disable synchronized FMV cutscene subtitles
    pub no_subtitles: bool,
    /// button prompt icon and text token mode override
    pub button_prompts: Option<ButtonPromptMode>,
    /// directory to dump decoded guest textures with CityHash64 filenames
    pub dump_textures: Option<String>,
    /// integer upscale factor (1..8) for dumped textures
    pub dump_textures_scale: Option<u32>,
    /// file to append observed guest texture hashes to
    pub texture_hashes: Option<String>,
    /// wireless UDS room relay address (`wss://...`, `lan`, or `host:port`)
    pub room: Option<String>,
    /// initial QR Code or camera picture file path
    pub qr: Option<String>,
}

const USAGE: &str = "\
Digimon Re:Digitize Re:Code - Native PC Runtime

usage: Digimon Re-Digitize Re-Code [rom.3ds|.cxi] [options]

Without a ROM argument it opens the library for the configured games folder.
The options below override saved settings for this run.

options:
  --renderer <vulkan|gl|software>  presentation backend (default: vulkan,
                                   or gl where Vulkan does not start)
  --rasterizer <hardware|software> where 3D graphics are drawn (default:
                                   hardware via Vulkan on the host GPU, or
                                   software where Vulkan is unavailable)
  --scale <n>                      window scale factor (default: 2)
  --layout <single|large_top|side_by_side|stacked|top_only|bottom_only>
                                   screen arrangement on startup
  --hud <auto|minimap|pip|deck|hidden>
                                   single-screen bottom HUD policy on startup
  --widescreen <off|16:9|21:9>     top screen aspect ratio on startup
  --fps <60|30>                    target frame rate for Decode (default: 60)
  --button-prompts <auto|3ds|xbox|ps|kb>
                                   button prompt icons and text tokens (default: auto)
  --no-subtitles                   disable synchronized FMV cutscene subtitles
  --dump-textures <dir>            dump rendered guest textures as PNG files
  --dump-textures-scale <1..8>     nearest-neighbor scale for dumped textures
  --texture-hashes <file>          log observed guest texture hashes to file
  --setup                          open the graphical First-Run ROM and mod setup view
  --dump-setup-ui <file.png>       render the First-Run Setup UI offscreen and exit
  (Esc opens the menu, F1 pauses, F2 locks mouse camera, F3 toggles 60/30 FPS,
   F4 moves PiP corner, F6 cycles HUD mode, F8 toggles dual deck / swaps screens,
   F9 cycles layout, F10 cycles widescreen, F11 goes fullscreen)
  --headless <frames>              run without a window and print a report
  --new3ds                         use New Nintendo 3DS hardware profile
  --profile                        collect a sampling profile and print it
  --recompiled <path>              load ahead-of-time native code (.dll, .so,
                                   or .dylib) or a directory holding
                                   <title id>.dll/.so/.dylib (default: the
                                   installed AOT module in the user data folder)
  --interpreter                    interpret everything, bypassing recompiled
                                   native code
  --mute                           play no sound
  --fullscreen                     start in full screen
  --at <x,y>                       open the window there, so full screen is on that screen
  --focus-pad                      controllers only play while the window is in front
  --fast-forward <n>               fast forward at most n times the console's speed
  --state-save <file>              with --headless, save the state to file after the frames
  --state-load <file>              start the game from a state saved to file
  --data <dir>                     where saves and user data live (default:
                                   ~/.local/share/Digimon Re-Digitize Re-Code,
                                   ~/Library/Application Support/Digimon Re-Digitize Re-Code,
                                   or %APPDATA%\\Digimon Re-Digitize Re-Code)
  -h, --help                       show this message

The system font cannot be generated: put a dump at sysdata/shared_font.bin, in
the working directory or where saves live, for titles that render text with it.
";

pub fn parse_from<I, S>(iter: I) -> Result<Options, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut rom = None;
    let mut options = Options {
        rom: None,
        renderer: None,
        scale: None,
        layout: None,
        hud: None,
        widescreen: None,
        headless: None,
        profile: false,
        new3ds: false,
        test_pattern: false,
        recompiled: None,
        hardware_rasterizer: None,
        data: None,
        interpreter: false,
        mute: false,
        fullscreen: false,
        at: None,
        focus_pad: false,
        fast_forward: None,
        state_save: Option::None,
        state_load: Option::None,
        setup: false,
        dump_setup_ui: None,
        fps: None,
        no_subtitles: false,
        button_prompts: None,
        dump_textures: None,
        dump_textures_scale: None,
        texture_hashes: None,
        room: None,
        qr: None,
    };

    let mut args = iter.into_iter().map(Into::into);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                std::process::exit(0);
            }
            "--renderer" => {
                let value = args.next().ok_or("--renderer needs a value")?;
                options.renderer = Some(
                    RendererKind::parse(&value).ok_or_else(|| format!("unknown renderer '{value}'"))?,
                );
            }
            "--scale" => {
                let value = args.next().ok_or("--scale needs a value")?;
                options.scale = Some(value.parse().map_err(|_| format!("'{value}' is not a scale"))?);
            }
            "--layout" => {
                let value = args.next().ok_or("--layout needs a value")?;
                options.layout = Some(
                    Screens::parse(&value).ok_or_else(|| {
                        format!(
                            "unknown layout '{value}' (expected single, stacked, side_by_side, large_top, top_only, or bottom_only)"
                        )
                    })?,
                );
            }
            other if other.starts_with("--layout=") => {
                let value = &other["--layout=".len()..];
                options.layout = Some(
                    Screens::parse(value).ok_or_else(|| {
                        format!(
                            "unknown layout '{value}' (expected single, stacked, side_by_side, large_top, top_only, or bottom_only)"
                        )
                    })?,
                );
            }
            "--hud" => {
                let value = args.next().ok_or("--hud needs a value")?;
                options.hud = Some(
                    SingleScreenMode::parse(&value).ok_or_else(|| {
                        format!("unknown --hud mode '{value}' (expected auto, minimap, pip, deck, or hidden)")
                    })?,
                );
            }
            other if other.starts_with("--hud=") => {
                let value = &other["--hud=".len()..];
                options.hud = Some(
                    SingleScreenMode::parse(value).ok_or_else(|| {
                        format!("unknown --hud mode '{value}' (expected auto, minimap, pip, deck, or hidden)")
                    })?,
                );
            }
            "--widescreen" => {
                let value = args.next().ok_or("--widescreen needs a value")?;
                options.widescreen = Some(
                    TopShape::parse(&value)
                        .ok_or_else(|| format!("unknown widescreen mode '{value}' (expected off, 16:9, or 21:9)"))?,
                );
            }
            other if other.starts_with("--widescreen=") => {
                let value = &other["--widescreen=".len()..];
                options.widescreen = Some(
                    TopShape::parse(value)
                        .ok_or_else(|| format!("unknown widescreen mode '{value}' (expected off, 16:9, or 21:9)"))?,
                );
            }
            "--headless" => {
                let value = args.next().ok_or("--headless needs a frame count")?;
                options.headless = Some(
                    value
                        .parse()
                        .map_err(|_| format!("'{value}' is not a frame count"))?,
                );
            }
            "--new3ds" => options.new3ds = true,
            "--rasterizer" => {
                let value = args.next().ok_or("--rasterizer needs a value")?;
                options.hardware_rasterizer = Some(match value.as_str() {
                    "hardware" | "vulkan" | "gpu" => true,
                    "software" | "cpu" => false,
                    other => return Err(format!("unknown rasterizer '{other}'")),
                });
            }
            "--recompiled" => {
                options.recompiled = Some(args.next().ok_or("--recompiled needs a path")?);
            }
            "--data" => {
                options.data = Some(args.next().ok_or("--data needs a directory")?);
            }
            "--interpreter" => options.interpreter = true,
            "--mute" => options.mute = true,
            "--fullscreen" => options.fullscreen = true,
            "--focus-pad" => options.focus_pad = true,
            "--state-save" => options.state_save = Some(args.next().ok_or("--state-save needs a file")?),
            "--state-load" => options.state_load = Some(args.next().ok_or("--state-load needs a file")?),
            "--setup" => options.setup = true,
            "--no-subtitles" => options.no_subtitles = true,
            "--button-prompts" => {
                let value = args.next().ok_or("--button-prompts needs a value (auto, 3ds, xbox, ps, or kb)")?;
                options.button_prompts = Some(
                    ButtonPromptMode::parse(&value).ok_or_else(|| {
                        format!("unknown --button-prompts value '{value}' (expected auto, 3ds, xbox, ps, or kb)")
                    })?,
                );
            }
            other if other.starts_with("--button-prompts=") => {
                let value = &other["--button-prompts=".len()..];
                options.button_prompts = Some(
                    ButtonPromptMode::parse(value).ok_or_else(|| {
                        format!("unknown --button-prompts value '{value}' (expected auto, 3ds, xbox, ps, or kb)")
                    })?,
                );
            }
            "--dump-textures" => {
                options.dump_textures = Some(args.next().ok_or("--dump-textures needs an output directory")?);
            }
            other if other.starts_with("--dump-textures=") => {
                options.dump_textures = Some(other["--dump-textures=".len()..].to_owned());
            }
            "--dump-textures-scale" => {
                let value = args.next().ok_or("--dump-textures-scale needs a value (1..8)")?;
                let scale: u32 = value
                    .parse()
                    .ok()
                    .filter(|&n| (1..=8).contains(&n))
                    .ok_or_else(|| format!("invalid --dump-textures-scale '{value}' (expected 1..8)"))?;
                options.dump_textures_scale = Some(scale);
            }
            other if other.starts_with("--dump-textures-scale=") => {
                let value = &other["--dump-textures-scale=".len()..];
                let scale: u32 = value
                    .parse()
                    .ok()
                    .filter(|&n| (1..=8).contains(&n))
                    .ok_or_else(|| format!("invalid --dump-textures-scale '{value}' (expected 1..8)"))?;
                options.dump_textures_scale = Some(scale);
            }
            "--texture-hashes" => {
                options.texture_hashes = Some(args.next().ok_or("--texture-hashes needs an output file")?);
            }
            other if other.starts_with("--texture-hashes=") => {
                options.texture_hashes = Some(other["--texture-hashes=".len()..].to_owned());
            }
            "--room" => {
                options.room = Some(args.next().ok_or("--room needs an address (wss://..., lan, or host:port)")?);
            }
            other if other.starts_with("--room=") => {
                options.room = Some(other["--room=".len()..].to_owned());
            }
            "--qr" => {
                options.qr = Some(args.next().ok_or("--qr needs an image path")?);
            }
            other if other.starts_with("--qr=") => {
                options.qr = Some(other["--qr=".len()..].to_owned());
            }
            "--dump-setup-ui" => {
                options.dump_setup_ui = Some(args.next().ok_or("--dump-setup-ui needs a PNG output path")?);
            }
            "--fps" => {
                let value = args.next().ok_or("--fps needs a value (60 or 30)")?;
                match value.trim() {
                    "60" => options.fps = Some(60),
                    "30" => options.fps = Some(30),
                    other => return Err(format!("unknown --fps value '{other}' (expected 60 or 30)")),
                }
            }
            other if other.starts_with("--fps=") => {
                let value = &other["--fps=".len()..];
                match value.trim() {
                    "60" => options.fps = Some(60),
                    "30" => options.fps = Some(30),
                    other => return Err(format!("unknown --fps value '{other}' (expected 60 or 30)")),
                }
            }
            "--fast-forward" => {
                let times = args.next().and_then(|v| v.parse::<u32>().ok()).filter(|&n| n >= 2);
                options.fast_forward = Some(times.ok_or("--fast-forward takes a speed of 2 or more")?);
            }
            "--at" => {
                let at = args.next().and_then(|v| {
                    let (x, y) = v.split_once(',')?;
                    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
                });
                options.at = Some(at.ok_or("--at takes x,y, as numbers")?);
            }
            "--profile" => options.profile = true,
            "--test-pattern" => options.test_pattern = true,
            // macOS hands an app it hasn't run b4 a process number
            other if cfg!(target_os = "macos") && other.starts_with("-psn_") => {}
            other if other.starts_with('-') => {
                return Err(format!("unknown option '{other}'"));
            }
            path => rom = Some(path.to_owned()),
        }
    }

    options.rom = rom;
    if options.headless.is_some() && options.rom.is_none() && !options.test_pattern {
        print!("{USAGE}");
        return Err("--headless needs a game".to_owned());
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_layout_and_widescreen_flags() {
        let opts = parse_from([
            "decode.3ds",
            "--layout",
            "large_top",
            "--widescreen",
            "16:9",
            "--mute",
        ])
        .unwrap();
        assert_eq!(opts.rom.as_deref(), Some("decode.3ds"));
        assert_eq!(opts.layout, Some(Screens::LargeTop));
        assert_eq!(opts.widescreen, Some(TopShape::Wide16x9));
        assert!(opts.mute);

        let opts2 = parse_from(["--layout=single", "--hud=minimap", "--widescreen=21:9"]).unwrap();
        assert_eq!(opts2.layout, Some(Screens::SingleScreen));
        assert_eq!(opts2.hud, Some(SingleScreenMode::Minimap));
        assert_eq!(opts2.widescreen, Some(TopShape::Wide21x9));

        let opts3 = parse_from([
            "--button-prompts=ps",
            "--dump-textures",
            "out_tex",
            "--dump-textures-scale",
            "4",
            "--texture-hashes",
            "hashes.txt",
        ])
        .unwrap();
        assert_eq!(opts3.button_prompts, Some(ButtonPromptMode::PlayStation));
        assert_eq!(opts3.dump_textures.as_deref(), Some("out_tex"));
        assert_eq!(opts3.dump_textures_scale, Some(4));
        assert_eq!(opts3.texture_hashes.as_deref(), Some("hashes.txt"));

        let opts4 = parse_from([
            "--room=wss://colosseum.digimonrevival.com/ws/uds",
            "--qr",
            "port/data/qr/qr_01.png",
        ])
        .unwrap();
        assert_eq!(opts4.room.as_deref(), Some("wss://colosseum.digimonrevival.com/ws/uds"));
        assert_eq!(opts4.qr.as_deref(), Some("port/data/qr/qr_01.png"));
    }
}
