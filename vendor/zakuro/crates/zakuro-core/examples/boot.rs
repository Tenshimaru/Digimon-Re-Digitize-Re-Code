//! `cargo run -p zakuro-core --example boot -- <rom> [frames]`

use std::collections::BTreeSet;

use zakuro_core::services::hid::{InputState, PadState};
use zakuro_core::{loader, Config, FrameOutcome};

fn env_var(primary: &str, legacy: &str) -> Result<String, std::env::VarError> {
    std::env::var(primary).or_else(|_| std::env::var(legacy))
}

fn env_var_os(primary: &str, legacy: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(primary).or_else(|| std::env::var_os(legacy))
}

fn main() {
    // Cranelift's JIT logs each shader it compiles in full at info
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info,cranelift_jit=warn")).init();

    let mut positional = Vec::new();
    let mut raw_args = std::env::args().skip(1);
    while let Some(arg) = raw_args.next() {
        match arg.as_str() {
            "--dump-textures" => {
                if let Some(dir) = raw_args.next() {
                    std::env::set_var("DECODE_DUMP_TEXTURES", &dir);
                    std::env::set_var("ZAKURO_DUMP_TEXTURES", &dir);
                }
            }
            "--dump-textures-scale" => {
                if let Some(scale) = raw_args.next() {
                    std::env::set_var("DECODE_DUMP_SCALE", &scale);
                    std::env::set_var("ZAKURO_DUMP_SCALE", &scale);
                }
            }
            "--texture-hashes" => {
                if let Some(file) = raw_args.next() {
                    std::env::set_var("DECODE_TEXTURE_HASHES", &file);
                    std::env::set_var("ZAKURO_TEXTURE_HASHES", &file);
                }
            }
            "--button-prompts" => {
                if let Some(mode) = raw_args.next() {
                    std::env::set_var("DECODE_INPUT_GLYPHS", &mode);
                }
            }
            _ => positional.push(arg),
        }
    }
    let mut args = positional.into_iter();
    let Some(path) = args.next() else {
        eprintln!("usage: boot <rom> [frames] [--dump-textures <dir>] [--dump-textures-scale <1..8>] [--texture-hashes <file>] [--button-prompts <3ds|xbox|ps|kb>]");
        std::process::exit(2);
    };
    let frames: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(60);

    let config = Config {
        // DECODE_NEW3DS=1 (or ZAKURO_NEW3DS=1) runs the title on a new 3DS
        new3ds: env_var("DECODE_NEW3DS", "ZAKURO_NEW3DS").is_ok_and(|v| v == "1"),
        // DECODE_NICK=name (or ZAKURO_NICK=name) names the console, which also tells it apart over local wireless
        username: env_var("DECODE_NICK", "ZAKURO_NICK").unwrap_or_else(|_| "Re:Code".into()),
        console_id: env_var("DECODE_NICK", "ZAKURO_NICK").map_or(0x5A4B_0000_0000_0001, |nick| {
            nick.bytes().fold(0xCBF2_9CE4_8422_2325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x0100_0000_01B3))
        }),
        language: env_var("DECODE_LANGUAGE", "ZAKURO_LANGUAGE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(zakuro_core::services::cfg::LANGUAGE_ENGLISH),
        // DECODE_RECOMPILED=path (or ZAKURO_RECOMPILED=path) runs the code 3dsrecomp built for the title
        recompiled: env_var("DECODE_RECOMPILED", "ZAKURO_RECOMPILED").ok().map(Into::into),
        // DECODE_FIND_RECOMPILED=1 (or ZAKURO_FIND_RECOMPILED=1) runs the lib 3dsrecomp installed for it
        find_recompiled: env_var_os("DECODE_FIND_RECOMPILED", "ZAKURO_FIND_RECOMPILED").is_some(),
        // DECODE_RASTERIZER=hardware (or ZAKURO_RASTERIZER=hardware) draws on the host GPU
        hardware_renderer: env_var("DECODE_RASTERIZER", "ZAKURO_RASTERIZER").is_ok_and(|v| v == "hardware"),
        // DECODE_RESOLUTION=3 (or ZAKURO_RESOLUTION=3) draws at 3x the console's resolution
        resolution: env_var("DECODE_RESOLUTION", "ZAKURO_RESOLUTION").ok().and_then(|v| v.parse().ok()).unwrap_or(1),
        // DECODE_UPDATE=file.cia runs the title w/ its update, DECODE_DLC=`a.cia:b.cia` w/ its DLC
        update: env_var_os("DECODE_UPDATE", "ZAKURO_UPDATE").map(Into::into),
        dlc: env_var_os("DECODE_DLC", "ZAKURO_DLC").map(|paths| std::env::split_paths(&paths).collect()).unwrap_or_default(),
        // DECODE_DATA=dir (or ZAKURO_DATA=dir) keeps saves in dir/user and takes mods from dir/mods
        // w/o it, the cwd's user folder and no mods
        data_dir: env_var_os("DECODE_DATA", "ZAKURO_DATA").map(Into::into),
        // DECODE_CLOCK=millis (or ZAKURO_CLOCK=millis) since 1900 starts the clock there so runs repeat exactly
        clock: env_var("DECODE_CLOCK", "ZAKURO_CLOCK").ok().and_then(|v| v.parse().ok()),
        // DECODE_PRESENT=direct draws on a device of the kind a Vulkan presenter shares, showing the screens straight from the GPU
        // DECODE_INTERPOLATE=1 draws the in between pictures (needs DECODE_PRESENT=direct) and saves them w/ the screens
        interpolate: env_var("DECODE_INTERPOLATE", "ZAKURO_INTERPOLATE").is_ok_and(|v| v == "1"),
        skip_idle_loops: env_var("DECODE_IDLE", "ZAKURO_IDLE").map_or(true, |v| v != "0"),
        // DECODE_3D=0.5 is the 3D slider position, the right eye's picture gets saved w/ the screens when the game draws one
        slider_3d: env_var("DECODE_3D", "ZAKURO_3D").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0),
        device: env_var("DECODE_PRESENT", "ZAKURO_PRESENT").is_ok_and(|v| v == "direct").then(|| {
            let device = zakuro_gpu::SharedDevice::new().unwrap_or_else(|error| {
                eprintln!("no device to show the screens from: {error}");
                std::process::exit(1);
            });
            std::sync::Arc::new(device)
        }),
        ..Config::default()
    };
    // ZAKURO_REPLAY=file plays back what ZAKURO_RECORD wrote in the frontend, from the same clock
    let mut replay = std::env::var_os("ZAKURO_REPLAY").map(|file| {
        zakuro_core::replay::Replay::open(std::path::Path::new(&file)).unwrap_or_else(|error| {
            eprintln!("could not read {}: {error}", file.to_string_lossy());
            std::process::exit(1);
        })
    });
    let config = Config { clock: replay.as_ref().map(|replay| replay.clock()).or(config.clock), ..config };
    let mut system = match loader::load(&path, config) {
        Ok(system) => system,
        Err(e) => {
            eprintln!("failed to load {path}: {e}");
            std::process::exit(1);
        }
    };

    if std::env::var("ZAKURO_PROFILE").is_ok() {
        system.enable_profiler();
    }

    // ZAKURO_ENHANCE="60 FPS" turns on the game's enhancements by name (comma separated)
    // ZAKURO_ENHANCE_OFF_AT=frame turns them all off there, like a player would in the cheats window
    let enhance = std::env::var("ZAKURO_ENHANCE").unwrap_or_default();
    for cheat in system.cheats.iter_mut().filter(|cheat| cheat.builtin && enhance.split(',').any(|name| name.trim() == cheat.name)) {
        cheat.enabled = true;
        println!("enhancement {} on", cheat.name);
    }
    let enhance_off_at: Option<u64> = std::env::var("ZAKURO_ENHANCE_OFF_AT").ok().and_then(|f| f.parse().ok());

    // ZAKURO_ROOM_HOST=port opens a room and joins it, ZAKURO_ROOM=`host:port` joins one, as ZAKURO_NICK, for local wireless w/ another run
    let _server = std::env::var("ZAKURO_ROOM_HOST").ok().and_then(|port| port.parse().ok()).map(|port| {
        zakuro_core::room::Server::start(port, "boot", "", 8).unwrap_or_else(|error| {
            eprintln!("could not open a room on port {port}: {error}");
            std::process::exit(1);
        })
    });
    let address = std::env::var("ZAKURO_ROOM").ok().or_else(|| _server.as_ref().map(|server| format!("127.0.0.1:{}", server.port())));
    let _connection = address.map(|address| {
        let nickname = std::env::var("ZAKURO_NICK").unwrap_or_else(|_| format!("boot{}", std::process::id()));
        let connection = zakuro_core::room::Connection::join(&address, &nickname, "").unwrap_or_else(|error| {
            eprintln!("could not join the room at {address}: {error}");
            std::process::exit(1);
        });
        system.room = Some(connection.link());
        println!("in the room at {address} as {nickname}");
        connection
    });

    // ZAKURO_CAMERA=picture.ppm is what the cameras see, a whole binary PPM, like showing them a QR code
    if let Some(path) = std::env::var_os("ZAKURO_CAMERA") {
        match std::fs::read(&path).ok().and_then(|bytes| read_ppm(&bytes)) {
            Some(picture) => system.camera = Some(Box::new(zakuro_core::camera::Still(std::sync::Arc::new(picture)))),
            None => eprintln!("could not read {} as a binary PPM", path.to_string_lossy()),
        }
    }

    // ZAKURO_MIC=noise is what the mic hears (blowing into it say), or ZAKURO_MIC=sound.wav, a 16 bit WAV on loop
    // ZAKURO_MIC_FRAMES=`900..1200` hears it only between those frames
    let mic_frame = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    if let Some(source) = std::env::var_os("ZAKURO_MIC") {
        let heard: Option<Box<dyn zakuro_core::microphone::Microphone>> = if source == "noise" {
            Some(Box::new(zakuro_core::microphone::Noise::new(0.8)))
        } else {
            std::fs::read(&source)
                .ok()
                .and_then(|bytes| zakuro_core::microphone::Recording::from_wav(&bytes))
                .map(|recording| Box::new(recording) as Box<dyn zakuro_core::microphone::Microphone>)
        };
        match heard {
            Some(heard) => {
                let frames = std::env::var("ZAKURO_MIC_FRAMES").ok().and_then(|spec| {
                    let (from, to) = spec.split_once('-')?;
                    Some(from.parse().ok()?..to.parse().ok()?)
                });
                system.microphone = Some(Box::new(Between { heard, frames, frame: mic_frame.clone() }));
            }
            None => eprintln!("could not read {} as a WAV of 16-bit samples", source.to_string_lossy()),
        }
    }

    println!("--- booting for {frames} frames ---");
    let start = std::time::Instant::now();
    // how long each frame took, shows the stutter an average hides
    let mut frame_times = Vec::with_capacity(frames as usize);
    let mut outcome = FrameOutcome::Completed;
    let mut executed = 0u64;
    // refreshes that showed an in between picture, for frame interpolation
    let mut betweens = 0u64;

    // headless runs never press a button otherwise
    // so a title parked on an intro or "press start" screen (most titles, most of the time) sits there the whole run
    let mash_buttons = std::env::var("ZAKURO_MASH_BUTTONS").is_ok();
    // mash up to a frame then follow ZAKURO_INPUT from there, to blitz thru the screens b4 one and act on it
    // ZAKURO_MASH_UNTIL=4400 w/ ZAKURO_MASH_BUTTONS
    let mash_until: Option<u64> = std::env::var("ZAKURO_MASH_UNTIL").ok().and_then(|f| f.parse().ok());

    // DECODE_INPUT / ZAKURO_INPUT=`300:A,420:DOWN+A` holds each listed button from that frame for a few frames, `500:@160x180` touches the bottom screen
    let script = env_var("DECODE_INPUT", "ZAKURO_INPUT")
        .map(|spec| parse_input_script(&spec))
        .unwrap_or_default();
    // frames to save the screens at besides the last one, DECODE_DUMP_AT / ZAKURO_DUMP_AT=900,1200
    let dump_at: BTreeSet<u64> = env_var("DECODE_DUMP_AT", "ZAKURO_DUMP_AT")
        .map(|spec| spec.split(',').filter_map(|f| f.trim().parse().ok()).collect())
        .unwrap_or_default();

    // verbose logs from one frame on only, so a late screen's trace isn't buried under everything b4 it
    // ZAKURO_LOG_FROM=1000 w/ RUST_LOG=`info,zakuro_gpu=trace`
    let log_from: Option<u64> = std::env::var("ZAKURO_LOG_FROM").ok().and_then(|f| f.parse().ok());
    if log_from.is_some() {
        log::set_max_level(log::LevelFilter::Info);
    }

    // everything the console played, written to a WAV at the end, ZAKURO_WAV=/tmp/zakuro.wav
    let wav = std::env::var("ZAKURO_WAV").ok();
    let mut audio: Vec<[i16; 2]> = Vec::new();

    // reads both screens after every frame like a window showing them does, to time a run like one
    // ZAKURO_PRESENT=1, or ZAKURO_PRESENT=direct for a presenter sharing the renderer's device
    let present = std::env::var("ZAKURO_PRESENT").is_ok();

    // what gets typed when a title opens the software keyboard, DECODE_KEYBOARD / ZAKURO_KEYBOARD=Taiga
    let typed = env_var("DECODE_KEYBOARD", "ZAKURO_KEYBOARD").unwrap_or_else(|_| "Taiga".to_owned());

    let profile_from: Option<u64> = std::env::var("ZAKURO_PROFILE_FROM").ok().and_then(|f| f.parse().ok());
    // ZAKURO_SWAP_AT=`frame:library` swaps the running game to that lib at that frame, like the frontend after a recompile
    // w/ `frame:library:built` it first moves built over library the way 3dsrecomp installs one
    let swap: Option<(u64, String, Option<String>)> = std::env::var("ZAKURO_SWAP_AT").ok().and_then(|spec| {
        let mut parts = spec.splitn(3, ':');
        Some((parts.next()?.parse().ok()?, parts.next()?.to_owned(), parts.next().map(str::to_owned)))
    });
    // ZAKURO_SAVE_AT=`frame:file` saves the state at that frame, ZAKURO_LOAD=file continues from a saved state at its frame
    let save_at: Option<(u64, String)> = std::env::var("ZAKURO_SAVE_AT").ok().and_then(|spec| {
        let (at, file) = spec.split_once(':')?;
        Some((at.parse().ok()?, file.to_owned()))
    });
    let mut first = 0;
    if let Some(file) = std::env::var_os("ZAKURO_LOAD") {
        let started = std::time::Instant::now();
        match std::fs::read(&file).map_err(|error| error.to_string()).and_then(|bytes| system.load_state(&bytes)) {
            Ok(()) => {
                first = system.frames;
                println!("loaded the state at frame {first} in {:?}", started.elapsed());
            }
            Err(error) => {
                eprintln!("could not load {}: {error}", file.to_string_lossy());
                std::process::exit(1);
            }
        }
    }
    // ZAKURO_LOAD_AT=`frame:file` loads a saved state at that frame once and continues from the state's frame
    let mut load_at: Option<(u64, String)> = std::env::var("ZAKURO_LOAD_AT").ok().and_then(|spec| {
        let (at, file) = spec.split_once(':')?;
        Some((at.parse().ok()?, file.to_owned()))
    });
    let mut frame = first;
    while frame < frames {
        if enhance_off_at == Some(frame) {
            for cheat in system.cheats.iter_mut().filter(|cheat| cheat.builtin && cheat.enabled) {
                cheat.enabled = false;
                println!("frame {frame}: enhancement {} off", cheat.name);
            }
        }
        if let Some((_, file)) = load_at.take_if(|(at, _)| *at == frame) {
            match std::fs::read(&file).map_err(|error| error.to_string()).and_then(|bytes| system.load_state(&bytes)) {
                Ok(()) => {
                    println!("frame {frame}: loaded the state, back at frame {}", system.frames);
                    frame = system.frames;
                }
                Err(error) => println!("frame {frame}: could not load the state, {error}"),
            }
        }
        if let Some((_, file)) = save_at.as_ref().filter(|(at, _)| *at == frame) {
            let started = std::time::Instant::now();
            match system.save_state().map_err(|error| error.to_string()).and_then(|bytes| {
                std::fs::write(file, &bytes).map_err(|error| error.to_string()).map(|()| bytes.len())
            }) {
                Ok(length) => println!("frame {frame}: saved the state, {} KiB, in {:?}", length / 1024, started.elapsed()),
                Err(error) => println!("frame {frame}: could not save the state, {error}"),
            }
        }
        if let Some((at, library, built)) = swap.as_ref().filter(|(at, ..)| *at == frame) {
            if let Some(built) = built {
                std::fs::rename(built, library).expect("moving the new library into place");
            }
            match loader::swap_recompiled(&mut system, std::path::Path::new(library)) {
                Ok(()) => println!("frame {at}: switched to {library}"),
                Err(error) => println!("frame {at}: could not switch, {error}"),
            }
            // which lib files are mapped rn, a deleted one is the old lib still loaded
            let maps = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
            let name = std::path::Path::new(library).file_name().unwrap().to_string_lossy().into_owned();
            let mapped: std::collections::BTreeSet<String> = maps
                .lines()
                .filter(|line| line.contains(&name))
                .map(|line| line.split_whitespace().skip(5).collect::<Vec<_>>().join(" "))
                .collect();
            println!("frame {at}: mapped {mapped:?}");
        }
        if profile_from == Some(frame) {
            system.enable_profiler();
        }
        if log_from == Some(frame) {
            log::set_max_level(log::LevelFilter::Trace);
            println!("--- verbose logging from frame {frame} ---");
        }
        let mashing = mash_buttons && (script.is_empty() || mash_until.is_some_and(|until| frame < until));
        if let Some(replay) = &mut replay {
            system.set_input(replay.input(frame));
        } else if !script.is_empty() && !mashing {
            let held = || script.iter().filter(|(start, ..)| (*start..*start + 6).contains(&frame));
            let buttons = held().fold(PadState::empty(), |held, (_, buttons, _)| held | *buttons);
            let touch = held().find_map(|(.., touch)| *touch);
            // circle pad directions push it all the way
            let axis = |plus: PadState, minus: PadState| buttons.contains(plus) as i8 as f32 - buttons.contains(minus) as i8 as f32;
            system.set_input(InputState {
                buttons,
                touch,
                circle_x: axis(PadState::CIRCLE_RIGHT, PadState::CIRCLE_LEFT),
                circle_y: axis(PadState::CIRCLE_UP, PadState::CIRCLE_DOWN),
                c_stick_x: axis(PadState::C_STICK_RIGHT, PadState::C_STICK_LEFT),
                c_stick_y: axis(PadState::C_STICK_UP, PadState::C_STICK_DOWN),
                ..InputState::default()
            });
        } else if mashing {
            let pressed = frame % 40 < 4;
            // some first boot prompts (language, EULA) want a touch instead of a button,
            // so tap the bottom screen's center while buttons are held
            let tap = (frame / 40) as u16;
            let x = 40 + (tap % 5) * 60;
            let y = 30 + ((tap / 5) % 6) * 35;
            // cycle thru every button one at a time so a screen wanting a specific one doesn't get skipped
            const BUTTONS: [PadState; 8] = [
                PadState::A,
                PadState::B,
                PadState::START,
                PadState::SELECT,
                PadState::X,
                PadState::Y,
                PadState::UP,
                PadState::DOWN,
            ];
            let button = BUTTONS[(frame / 40) as usize % BUTTONS.len()];
            system.set_input(InputState {
                buttons: if pressed { button } else { PadState::empty() },
                touch: if pressed { Some((x, y)) } else { None },
                ..InputState::default()
            });
        }
        mic_frame.store(frame, std::sync::atomic::Ordering::Relaxed);
        let frame_start = std::time::Instant::now();
        let faults = system.memory.fault_summary().len();
        outcome = system.run_frame();
        executed = frame + 1;
        betweens += system.shows_between() as u64;
        // which frame touched a new unmapped page
        if system.memory.fault_summary().len() != faults {
            println!("frame {executed}: touched an unmapped page");
        }
        if let Some(request) = system.keyboard_request() {
            let confirm = request.buttons.len() - 1;
            system.answer_keyboard(&typed, confirm);
        }
        if present {
            for (screen, _) in SCREENS {
                if system.gpu_screen(screen).is_none() {
                    std::hint::black_box(system.read_screen_scaled(screen));
                }
            }
        }
        frame_times.push(frame_start.elapsed());
        // taken each frame like the app does, otherwise piled up samples cost every audio frame a move of the whole queue
        let sound = system.take_audio();
        if wav.is_some() {
            audio.extend(sound);
        }
        if dump_at.contains(&executed) {
            if let Some(right) = system.read_right_eye_scaled() {
                save_picture(&right, &temp(&format!("zakuro-top-right-{executed}.ppm")));
            }
            for (screen, name) in SCREENS {
                save_screen(&mut system, screen, &temp(&format!("zakuro-{name}-{executed}.ppm")));
                // and as the GPU has them, in between pictures included
                if system.gpu.interpolates() {
                    if let Some(own) = system.upright_screen(screen, false) {
                        save_picture(&own, &temp(&format!("zakuro-{name}-gpu-{executed}.ppm")));
                    }
                    if let Some(between) = system.upright_screen(screen, true) {
                        save_picture(&between, &temp(&format!("zakuro-{name}-between-{executed}.ppm")));
                    }
                }
            }
            if std::env::var("ZAKURO_SINGLE_SCREEN").is_ok_and(|v| v != "0") {
                save_single_screen_composite(&mut system, executed, &temp(&format!("zakuro-single-{executed}.ppm")));
            }
            if let Some(matches) = system.interpolation_matches() {
                println!("frame {executed}: {matches:?}, in between {}", system.shows_between());
            }
            // ZAKURO_DUMP_MEM_AT=1 saves the ZAKURO_DUMP_MEM ranges w/ the screens too, to watch memory change frame to frame
            if std::env::var("ZAKURO_DUMP_MEM_AT").is_ok() {
                for (addr, len) in std::env::var("ZAKURO_DUMP_MEM").iter().flat_map(|spec| {
                    spec.split(';')
                        .filter_map(|range| {
                            let (addr, len) = range.split_once(',')?;
                            Some((u32::from_str_radix(addr.trim_start_matches("0x"), 16).ok()?, len.parse::<usize>().ok()?))
                        })
                        .collect::<Vec<_>>()
                }) {
                    let mut bytes = vec![0u8; len];
                    system.memory.read_bytes(addr, &mut bytes);
                    let _ = std::fs::write(temp(&format!("zakuro-dump-0x{addr:08X}-{executed}.bin")), &bytes);
                }
            }
        }
        if outcome != FrameOutcome::Completed {
            break;
        }
        frame += 1;
    }

    let elapsed = start.elapsed();
    if let Some(path) = &wav {
        match write_wav(path, &audio) {
            Ok(()) => println!("wrote {} seconds of sound to {path}", audio.len() / zakuro_core::AUDIO_SAMPLE_RATE as usize),
            Err(error) => eprintln!("could not write {path}, {error}"),
        }
    }
    println!("\n--- result ---");
    println!("outcome:       {outcome:?} after {executed} frames in {elapsed:.2?}");
    // ZAKURO_SLOW=25 lists frames over 25 ms, to see when a stutter happens
    if let Some(limit) = std::env::var("ZAKURO_SLOW").ok().and_then(|ms| ms.parse::<f64>().ok()) {
        let slow: Vec<String> = frame_times
            .iter()
            .enumerate()
            .filter(|(_, time)| time.as_secs_f64() * 1000.0 > limit)
            .map(|(frame, time)| format!("{}:{:.0}", frame + 1, time.as_secs_f64() * 1000.0))
            .collect();
        println!("slow frames:   {}", slow.join(" "));
    }
    if !frame_times.is_empty() {
        frame_times.sort_unstable();
        let at = |part: f64| frame_times[((frame_times.len() - 1) as f64 * part) as usize].as_secs_f64() * 1000.0;
        let slow = frame_times.iter().filter(|time| time.as_secs_f64() > 1.0 / 60.0).count();
        println!(
            "frame times:   median {:.1} ms, 95% {:.1} ms, 99% {:.1} ms, worst {:.1} ms, {slow} over a 60th of a second",
            at(0.5),
            at(0.95),
            at(0.99),
            at(1.0)
        );
    }
    if system.gpu.interpolates() {
        println!("in between:    {betweens} of {executed} refreshes");
    }
    println!("instructions:  {}", system.cpu.cycles);
    let fallbacks = system.recompiled.as_ref().map_or(0, |lib| lib.fallbacks());
    println!(
        "recompiled: {} instrs | interpreted: {} instrs (fallbacks: {})",
        system.recompiled_instructions,
        system.interpreted_instructions,
        fallbacks
    );
    let shader_stats = system.gpu.shader_stats();
    println!(
        "shaders:       aot_prewarmed={} compiled_draws={} interpreted_draws={} cache_hits={}",
        shader_stats.aot_prewarmed,
        shader_stats.compiled_draws,
        shader_stats.interpreted_draws,
        shader_stats.cache_hits
    );
    if system.interpreted_instructions > 0
        || fallbacks > 0
        || !system.interpreted_pcs.is_empty()
        || !system.fallback_pcs.is_empty()
    {
        if !system.interpreted_pcs.is_empty() {
            let mut top: Vec<_> = system.interpreted_pcs.iter().collect();
            top.sort_by_key(|&(_, &hits)| std::cmp::Reverse(hits));
            println!("interpreted pcs ({} distinct):", top.len());
            for (&(pc, thumb), &hits) in top.into_iter().take(20) {
                let mode = if thumb { "T" } else { "A" };
                let lr = system.interpreted_lrs.get(&(pc, thumb)).copied().unwrap_or(0);
                println!("  0x{pc:08X} {mode} (lr 0x{lr:08X}) x{hits}");
            }
        }
        if !system.fallback_pcs.is_empty() {
            let mut top: Vec<_> = system.fallback_pcs.iter().collect();
            top.sort_by_key(|&(_, &hits)| std::cmp::Reverse(hits));
            println!("fallback pcs ({} distinct):", top.len());
            for (&(pc, opcode), &hits) in top.into_iter().take(20) {
                println!("  0x{pc:08X} opcode 0x{opcode:08X} x{hits}");
            }
        }
    }
    if system.idle.skipped > 0 {
        println!("idle skipped:  {} cycles of loops that changed nothing", system.idle.skipped);
    }
    if system.spin.skipped > 0 {
        println!("spin skipped:  {} cycles in {} turns of loops polling the clock", system.spin.skipped, system.spin.turns);
    }
    println!(
        "speed:         {:.2} MIPS",
        system.cpu.cycles as f64 / elapsed.as_secs_f64() / 1_000_000.0
    );
    println!("pc:            0x{:08X}", system.cpu.current_pc());
    println!("threads:       {}", system.kernel.threads.len());
    for thread in &system.kernel.threads {
        println!(
            "  {:<10} {:?} prio {} pc 0x{:08X}",
            thread.name, thread.status, thread.priority, thread.context.regs[15]
        );
        println!(
            "             r4 0x{:08X} r5 0x{:08X} r6 0x{:08X}",
            thread.context.regs[4], thread.context.regs[5], thread.context.regs[6]
        );
        if thread.status.is_blocked() {
            println!("             {}", system.kernel.describe_wait(thread.id));
            println!(
                "             lr 0x{:08X} sp 0x{:08X} r0 0x{:08X} r1 0x{:08X}",
                thread.context.regs[14],
                thread.context.regs[13],
                thread.context.regs[0],
                thread.context.regs[1]
            );
        }
    }

    if let Ok(spec) = std::env::var("ZAKURO_DUMP_MEM") {
        for range in spec.split(';') {
            let mut parts = range.split(',');
            let (Some(addr), Some(len)) = (parts.next(), parts.next()) else {
                continue;
            };
            let addr = u32::from_str_radix(addr.trim_start_matches("0x"), 16).unwrap();
            let len: usize = len.parse().unwrap();
            let mut bytes = vec![0u8; len];
            system.memory.read_bytes(addr, &mut bytes);
            let path = temp(&format!("zakuro-dump-0x{addr:08X}.bin"));
            std::fs::write(&path, &bytes).unwrap();
            println!("dumped 0x{addr:08X}..+0x{len:X} -> {path}");
        }
    }

    println!("handles:       {}", system.kernel.handles.len());
    if std::env::var("ZAKURO_HANDLES").is_ok() {
        let mut handles: Vec<_> = system.kernel.handles.iter().collect();
        handles.sort_by_key(|&(handle, _)| handle);
        for (handle, object) in handles {
            let kind = system.kernel.objects.get(object).map_or("missing", |o| o.type_name());
            println!("  0x{handle:08X} {kind} {}", system.kernel.handles.label(handle));
        }
    }
    println!(
        "services:      {}",
        system
            .services_seen
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(" ")
    );

    if !system.unimplemented_svcs.is_empty() {
        let list: Vec<String> = system
            .unimplemented_svcs
            .iter()
            .map(|n| format!("0x{n:02X}"))
            .collect();
        println!("missing svcs:  {}", list.join(" "));
    }

    if !system.services.unimplemented.is_empty() {
        println!("missing service commands:");
        let mut by_service: std::collections::BTreeMap<String, BTreeSet<String>> =
            Default::default();
        for ((service, command), count) in &system.services.unimplemented {
            by_service
                .entry(service.clone())
                .or_default()
                .insert(format!("0x{command:04X}x{count}"));
        }
        for (service, commands) in by_service {
            println!(
                "  {:<12} {}",
                service,
                commands.into_iter().collect::<Vec<_>>().join(" ")
            );
        }
    }

    let threads = system.profiled_threads();
    if !threads.is_empty() {
        let total: u64 = threads.iter().map(|(_, hits)| hits).sum();
        println!("profiled threads:");
        for (thread, hits) in threads {
            println!("  {thread:<8} {:5.1}%", hits as f64 * 100.0 / total as f64);
        }
    }
    let hot = system.hot_spots(std::env::var("ZAKURO_HOT").ok().and_then(|v| v.parse().ok()).unwrap_or(15));
    if !hot.is_empty() {
        println!("hot spots:");
        for (thread, pc, hits) in hot {
            println!("  {thread:<8} 0x{pc:08X}  {hits}");
        }
    }

    if !system.cro.modules.is_empty() {
        println!("modules:");
        for module in &system.cro.modules {
            println!(
                "  {:<20} at 0x{:08X}, {} exports",
                module.name,
                module.base,
                module.exports.len()
            );
        }
    }
    if !system.cro.unresolved.is_empty() {
        println!(
            "unresolved imports: {}",
            system.cro.unresolved.join(" ")
        );
    }

    // save what the screens hold so there's something to look at, not just read
    for (screen, name) in SCREENS {
        let path = temp(&format!("zakuro-{name}.ppm"));
        let distinct = save_screen(&mut system, screen, &path);
        let sample: Vec<String> = distinct
            .iter()
            .take(4)
            .map(|c| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
            .collect();
        println!(
            "{name} screen:   {} distinct colors {} -> {path}",
            distinct.len(),
            sample.join(" ")
        );
    }
    if std::env::var("ZAKURO_SINGLE_SCREEN").is_ok_and(|v| v != "0") {
        let path = temp("zakuro-single.ppm");
        save_single_screen_composite(&mut system, executed, &path);
    }

    for (index, name) in [(0, "top"), (1, "bottom")] {
        let config = system.gpu.framebuffers[index];
        println!(
            "{name} framebuffer: A 0x{:08X} B 0x{:08X} active {} (showing 0x{:08X}, right eye 0x{:08X}) \
             stride {} format 0x{:X}",
            config.address_a_left,
            config.address_b_left,
            config.active,
            config.address_left(),
            config.address_right(),
            config.stride,
            config.format
        );
    }

    println!("gpu:           {}", system.status_line());
    if !system.fatal_errors.is_empty() {
        println!("fatal errors:  {}", system.fatal_errors.join("; "));
    }

    let faults = system.memory.fault_summary();
    if !faults.is_empty() {
        println!("unmapped pages touched: {}", faults.len());
        for (addr, count) in faults.iter().take(10) {
            println!("  0x{addr:08X} x{count}");
        }
    }

    if !system.debug_output.is_empty() {
        println!("--- guest debug output ---\n{}", system.debug_output);
    }

    if system.config.strict_recomp {
        if system.config.hardware_renderer && shader_stats.interpreted_draws > 0 {
            eprintln!(
                "strict zero-interp gate failed: {} interpreted GPU shader draws",
                shader_stats.interpreted_draws
            );
            std::process::exit(1);
        }
        if outcome == FrameOutcome::Faulted || system.interpreted_instructions > 0 || fallbacks > 0 {
            std::process::exit(1);
        }
    }
}

const SCREENS: [(zakuro_common::Screen, &str); 2] = [
    (zakuro_common::Screen::Top, "top"),
    (zakuro_common::Screen::Bottom, "bottom"),
];

/// writes a screen as a PPM and returns its distinct colors
fn save_screen(
    system: &mut zakuro_core::System,
    screen: zakuro_common::Screen,
    path: &str,
) -> std::collections::HashSet<[u8; 3]> {
    let (mut pixels, width, height) = {
        let (arc, w, h) = system.read_screen_scaled(screen);
        ((*arc).clone(), w, h)
    };
    if screen == zakuro_common::Screen::Top {
        maybe_draw_headless_subtitle(system, &mut pixels, width, height);
    }
    let mut ppm = format!("P6\n{width} {height}\n255\n").into_bytes();
    for chunk in pixels.as_chunks::<4>().0 {
        ppm.extend_from_slice(&chunk[..3]);
    }
    let _ = std::fs::write(path, ppm);
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| [c[0], c[1], c[2]])
        .collect()
}

/// saves a picture as a PPM
fn save_picture((pixels, width, height): &zakuro_core::Screen, path: &str) {
    let mut ppm = format!("P6\n{width} {height}\n255\n").into_bytes();
    for chunk in pixels.as_chunks::<4>().0 {
        ppm.extend_from_slice(&chunk[..3]);
    }
    let _ = std::fs::write(path, ppm);
}

/// composites the active 16:9 / 21:9 single-screen view using P10_EXE's verified .bss UI flags
fn save_single_screen_composite(system: &mut zakuro_core::System, frame: u64, path: &str) {
    use zakuro_gpu::{compose_single_screen_rgba, PipCorner, SingleScreenSpec};
    const MINIMAP_CROP: [f32; 4] = [50.0 / 320.0, 42.0 / 240.0, 252.0 / 320.0, 180.0 / 240.0];

    let read_u32 = |mem: &mut zakuro_core::memory::Memory, va: u32| -> u32 {
        if !mem.is_readable(va, 4) {
            return 0;
        }
        let mut b = [0u8; 4];
        mem.read_bytes(va, &mut b);
        u32::from_le_bytes(b)
    };

    let camp_mode = read_u32(&mut system.memory, 0x0055_82F8);
    let battle_mgr = read_u32(&mut system.memory, 0x004E_5250);
    let camp_menu_a = read_u32(&mut system.memory, 0x004F_9FBC);
    let camp_menu_b = read_u32(&mut system.memory, 0x004F_9F5C);
    let talk_state = read_u32(&mut system.memory, 0x0055_83F8);
    let title_ui_count = read_u32(&mut system.memory, 0x0052_6770);

    let mode_override = std::env::var("DECODE_SINGLE_SCREEN_MODE").unwrap_or_default();
    let (phase_name, spec) = match mode_override.trim().to_ascii_lowercase().as_str() {
        "deck" => ("DeckOverride", SingleScreenSpec::InteractiveDeck),
        "hidden" => ("HiddenOverride", SingleScreenSpec::CinematicFull),
        "minimap" => (
            "MinimapOverride",
            SingleScreenSpec::CornerPip {
                corner: PipCorner::TopRight,
                uv_crop: MINIMAP_CROP,
                height_ratio: 0.28,
                margin_ratio: 0.03,
            },
        ),
        "pip" => (
            "PipOverride",
            SingleScreenSpec::CornerPip {
                corner: PipCorner::TopRight,
                uv_crop: [0.0, 0.0, 1.0, 1.0],
                height_ratio: 0.30,
                margin_ratio: 0.03,
            },
        ),
        _ if camp_mode == 4 || camp_menu_a != 0 || camp_menu_b != 0 => {
            ("InteractiveDeck", SingleScreenSpec::InteractiveDeck)
        }
        _ if talk_state != 0 => ("CinematicFull", SingleScreenSpec::CinematicFull),
        _ if battle_mgr != 0 || camp_mode == 0x1F => (
            "BattleHud",
            SingleScreenSpec::CornerPip {
                corner: PipCorner::TopRight,
                uv_crop: [0.0, 0.0, 1.0, 1.0],
                height_ratio: 0.30,
                margin_ratio: 0.03,
            },
        ),
        _ if camp_mode <= 1 && title_ui_count != 0 => {
            ("InteractiveDeck", SingleScreenSpec::InteractiveDeck)
        }
        _ if camp_mode <= 1 => ("CinematicFull", SingleScreenSpec::CinematicFull),
        _ if camp_mode == 3 => (
            "FieldMinimap",
            SingleScreenSpec::CornerPip {
                corner: PipCorner::TopRight,
                uv_crop: MINIMAP_CROP,
                height_ratio: 0.28,
                margin_ratio: 0.03,
            },
        ),
        _ => ("InteractiveDeck", SingleScreenSpec::InteractiveDeck),
    };

    let aspect_str = std::env::var("DECODE_WIDESCREEN_ASPECT").unwrap_or_else(|_| "1.777778".into());
    let aspect: f32 = match aspect_str.trim() {
        "21:9" => 21.0 / 9.0,
        "16:9" => 16.0 / 9.0,
        "5:3" => 5.0 / 3.0,
        other => other.parse::<f32>().unwrap_or(16.0 / 9.0),
    };
    let top_w_logical = 240.0 * aspect;
    let out_h = 720u32;
    let out_w = ((out_h as f32 * aspect).round() as u32).max(400);

    let (top_px, top_sw, top_sh) = system.read_screen_scaled(zakuro_common::Screen::Top);
    let (btm_px, btm_sw, btm_sh) = system.read_screen_scaled(zakuro_common::Screen::Bottom);
    let mut rgba = compose_single_screen_rgba(
        out_w,
        out_h,
        top_w_logical,
        spec,
        (&top_px, top_sw, top_sh),
        (&btm_px, btm_sw, btm_sh),
    );
    maybe_draw_headless_subtitle(system, &mut rgba, out_w, out_h);
    let mut ppm = format!("P6\n{out_w} {out_h}\n255\n").into_bytes();
    for chunk in rgba.as_chunks::<4>().0 {
        ppm.extend_from_slice(&chunk[..3]);
    }
    let _ = std::fs::write(path, ppm);
    println!(
        "[single-screen] frame {frame}: phase={phase_name} ({out_w}x{out_h}) state=(mode=0x{camp_mode:02X}, battle=0x{battle_mgr:08X}, menu=0x{camp_menu_a:08X}/0x{camp_menu_b:08X}, talk=0x{talk_state:02X}) -> {path}"
    );
}

struct HeadlessCue {
    start_ms: u64,
    end_ms: u64,
    speaker: String,
    en: String,
    pt: String,
    ja: String,
}

fn env_truthy_boot(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| {
        let t = v.trim();
        !t.is_empty() && t != "0" && !t.eq_ignore_ascii_case("false")
    })
}

fn load_headless_subtitles() -> std::collections::BTreeMap<String, Vec<HeadlessCue>> {
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("DECODE_SUBTITLES_FILE") {
        candidates.push(std::path::PathBuf::from(p));
    }
    if let Some(d) = env_var_os("DECODE_DATA", "ZAKURO_DATA") {
        candidates.push(std::path::PathBuf::from(d).join("subtitles").join("moflex_subtitles.json"));
    }
    candidates.push(std::path::PathBuf::from("port/data/subtitles/moflex_subtitles.json"));
    let mut text = None;
    for c in candidates {
        if let Ok(s) = std::fs::read_to_string(&c) {
            text = Some(s);
            break;
        }
    }
    let Some(raw) = text else {
        return std::collections::BTreeMap::new();
    };
    parse_subtitles_json_minimal(&raw)
}

fn parse_subtitles_json_minimal(raw: &str) -> std::collections::BTreeMap<String, Vec<HeadlessCue>> {
    fn skip_ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\r' | b'\n') {
            *i += 1;
        }
    }
    fn parse_str(b: &[u8], i: &mut usize) -> Option<String> {
        skip_ws(b, i);
        if b.get(*i) != Some(&b'"') {
            return None;
        }
        *i += 1;
        let mut out = String::new();
        while *i < b.len() {
            let c = b[*i];
            *i += 1;
            if c == b'"' {
                return Some(out);
            }
            if c == b'\\' {
                let esc = *b.get(*i)?;
                *i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hex = std::str::from_utf8(b.get(*i..*i + 4)?).ok()?;
                        *i += 4;
                        let code = u32::from_str_radix(hex, 16).ok()?;
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                        }
                    }
                    other => out.push(other as char),
                }
            } else {
                let start = *i - 1;
                let mut end = *i;
                while end < b.len() && (b[end] & 0xC0) == 0x80 {
                    end += 1;
                }
                let s = std::str::from_utf8(b.get(start..end)?).ok()?;
                out.push_str(s);
                *i = end;
            }
        }
        None
    }
    fn parse_u64(b: &[u8], i: &mut usize) -> Option<u64> {
        skip_ws(b, i);
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        std::str::from_utf8(b.get(start..*i)?).ok()?.parse().ok()
    }
    fn skip_val(b: &[u8], i: &mut usize) {
        skip_ws(b, i);
        match b.get(*i).copied() {
            Some(b'"') => { let _ = parse_str(b, i); }
            Some(b'{') => {
                *i += 1;
                loop {
                    skip_ws(b, i);
                    if b.get(*i) == Some(&b'}') { *i += 1; return; }
                    if parse_str(b, i).is_none() { return; }
                    skip_ws(b, i);
                    if b.get(*i) == Some(&b':') { *i += 1; }
                    skip_val(b, i);
                    skip_ws(b, i);
                    if b.get(*i) == Some(&b',') { *i += 1; } else if b.get(*i) == Some(&b'}') { *i += 1; return; } else { return; }
                }
            }
            Some(b'[') => {
                *i += 1;
                loop {
                    skip_ws(b, i);
                    if b.get(*i) == Some(&b']') { *i += 1; return; }
                    skip_val(b, i);
                    skip_ws(b, i);
                    if b.get(*i) == Some(&b',') { *i += 1; } else if b.get(*i) == Some(&b']') { *i += 1; return; } else { return; }
                }
            }
            Some(_) => {
                while *i < b.len() && !matches!(b[*i], b',' | b'}' | b']' | b' ' | b'\n' | b'\r' | b'\t') {
                    *i += 1;
                }
            }
            None => {}
        }
    }

    let b = raw.as_bytes();
    let mut i = 0;
    let mut out = std::collections::BTreeMap::new();
    skip_ws(b, &mut i);
    if b.get(i) != Some(&b'{') { return out; }
    i += 1;
    loop {
        skip_ws(b, &mut i);
        if b.get(i) == Some(&b'}') { break; }
        let Some(k) = parse_str(b, &mut i) else { break; };
        skip_ws(b, &mut i);
        if b.get(i) == Some(&b':') { i += 1; }
        if k != "movies" {
            skip_val(b, &mut i);
        } else {
            skip_ws(b, &mut i);
            if b.get(i) != Some(&b'{') { break; }
            i += 1;
            loop {
                skip_ws(b, &mut i);
                if b.get(i) == Some(&b'}') { i += 1; break; }
                let Some(mkey) = parse_str(b, &mut i) else { break; };
                skip_ws(b, &mut i);
                if b.get(i) == Some(&b':') { i += 1; }
                let mut cues = Vec::new();
                skip_ws(b, &mut i);
                if b.get(i) == Some(&b'{') {
                    i += 1;
                    loop {
                        skip_ws(b, &mut i);
                        if b.get(i) == Some(&b'}') { i += 1; break; }
                        let Some(mk) = parse_str(b, &mut i) else { break; };
                        skip_ws(b, &mut i);
                        if b.get(i) == Some(&b':') { i += 1; }
                        if mk != "cues" {
                            skip_val(b, &mut i);
                        } else {
                            skip_ws(b, &mut i);
                            if b.get(i) == Some(&b'[') {
                                i += 1;
                                loop {
                                    skip_ws(b, &mut i);
                                    if b.get(i) == Some(&b']') { i += 1; break; }
                                    if b.get(i) != Some(&b'{') { break; }
                                    i += 1;
                                    let (mut start_ms, mut end_ms) = (0u64, 0u64);
                                    let (mut speaker, mut en, mut pt, mut ja) = (String::new(), String::new(), String::new(), String::new());
                                    loop {
                                        skip_ws(b, &mut i);
                                        if b.get(i) == Some(&b'}') { i += 1; break; }
                                        let Some(ck) = parse_str(b, &mut i) else { break; };
                                        skip_ws(b, &mut i);
                                        if b.get(i) == Some(&b':') { i += 1; }
                                        match ck.as_str() {
                                            "start_ms" => start_ms = parse_u64(b, &mut i).unwrap_or(0),
                                            "end_ms" => end_ms = parse_u64(b, &mut i).unwrap_or(0),
                                            "speaker" => speaker = parse_str(b, &mut i).unwrap_or_default(),
                                            "en" => en = parse_str(b, &mut i).unwrap_or_default(),
                                            "pt" => pt = parse_str(b, &mut i).unwrap_or_default(),
                                            "ja" => ja = parse_str(b, &mut i).unwrap_or_default(),
                                            _ => skip_val(b, &mut i),
                                        }
                                        skip_ws(b, &mut i);
                                        if b.get(i) == Some(&b',') { i += 1; }
                                    }
                                    cues.push(HeadlessCue { start_ms, end_ms, speaker, en, pt, ja });
                                    skip_ws(b, &mut i);
                                    if b.get(i) == Some(&b',') { i += 1; }
                                }
                            }
                        }
                        skip_ws(b, &mut i);
                        if b.get(i) == Some(&b',') { i += 1; }
                    }
                }
                out.insert(mkey.to_ascii_lowercase(), cues);
                skip_ws(b, &mut i);
                if b.get(i) == Some(&b',') { i += 1; }
            }
        }
        skip_ws(b, &mut i);
        if b.get(i) == Some(&b',') { i += 1; }
    }
    out
}

fn maybe_draw_headless_subtitle(system: &zakuro_core::System, rgba: &mut [u8], w: u32, h: u32) {
    if env_truthy_boot("DECODE_VANILLA") || env_truthy_boot("DECODE_NO_SUBTITLES") {
        return;
    }
    let Some((movie_path, elapsed_ms)) = system.active_movie_playback() else {
        return;
    };
    let lang = std::env::var("DECODE_LANG").unwrap_or_else(|_| "en".to_owned()).to_ascii_lowercase();
    if lang.starts_with("ja") && !env_truthy_boot("DECODE_SUBTITLES_FORCE_JA") {
        return;
    }
    let subs = load_headless_subtitles();
    let key = movie_path.trim().replace('\\', "/").trim_start_matches("romfs:/").to_ascii_lowercase();
    let fname = key.rsplit('/').next().unwrap_or(&key);
    let Some(cues) = subs.get(&key).or_else(|| {
        subs.iter().find(|(k, _)| k.rsplit('/').next().unwrap_or(k).eq_ignore_ascii_case(fname)).map(|(_, v)| v)
    }) else {
        return;
    };
    let Some(cue) = cues.iter().find(|c| elapsed_ms >= c.start_ms && elapsed_ms <= c.end_ms) else {
        return;
    };
    let text = if lang.starts_with("pt") {
        if !cue.pt.is_empty() { &cue.pt } else { &cue.en }
    } else if lang.starts_with("ja") {
        if !cue.ja.is_empty() { &cue.ja } else { &cue.en }
    } else {
        &cue.en
    };
    if text.trim().is_empty() {
        return;
    }
    draw_subtitle_pill_rgba(rgba, w, h, &cue.speaker, text);
}

fn draw_subtitle_pill_rgba(rgba: &mut [u8], w: u32, h: u32, _speaker: &str, text: &str) {
    use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
    let font_dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let font_bytes = ["YuGothM.ttc", "meiryo.ttc", "segoeui.ttf", "arial.ttf"]
        .into_iter()
        .find_map(|name| std::fs::read(font_dir.join(name)).ok());
    let Some(bytes) = font_bytes else { return; };
    let Ok(font) = FontRef::try_from_slice_and_index(&bytes, 0) else { return; };

    let px_size = (h as f32 * 0.044).clamp(18.0, 34.0);
    let scale = PxScale::from(px_size);
    let sf = font.as_scaled(scale);
    let lines: Vec<&str> = text.lines().collect();

    let measure = |f: &ab_glyph::PxScaleFont<&FontRef<'_>>, s: &str| -> f32 {
        s.chars().map(|ch| f.h_advance(font.glyph_id(ch))).sum::<f32>()
    };
    let line_h = (px_size * 1.24).round() as i32;
    let total_h = line_h * lines.len() as i32;
    let margin_b = (h as f32 * 0.072).round() as i32;
    let y0 = (h as i32 - margin_b - total_h).max(4);
    let stroke_r = (px_size * 0.085).round().clamp(2.0, 3.0) as i32;

    let blend_px = |buf: &mut [u8], px: i32, py: i32, rgb: [f32; 3], a: f32| {
        if px >= 0 && px < w as i32 && py >= 0 && py < h as i32 {
            let off = ((py as u32 * w + px as u32) * 4) as usize;
            let k = a.clamp(0.0, 1.0);
            buf[off] = (buf[off] as f32 * (1.0 - k) + rgb[0] * k).clamp(0.0, 255.0) as u8;
            buf[off + 1] = (buf[off + 1] as f32 * (1.0 - k) + rgb[1] * k).clamp(0.0, 255.0) as u8;
            buf[off + 2] = (buf[off + 2] as f32 * (1.0 - k) + rgb[2] * k).clamp(0.0, 255.0) as u8;
            buf[off + 3] = 255;
        }
    };

    let mut draw_line_pass = |s: &str, cy: f32, ox: i32, oy: i32, rgb: [f32; 3], alpha: f32| {
        let lw = measure(&sf, s);
        let mut cursor_x = ((w as f32 - lw) * 0.5).max(16.0);
        let baseline = cy + sf.ascent();
        for ch in s.chars() {
            let gid = font.glyph_id(ch);
            let adv = sf.h_advance(gid);
            let glyph = gid.with_scale_and_position(scale, ab_glyph::point(cursor_x, baseline));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let px = bounds.min.x as i32 + gx as i32 + ox;
                    let py = bounds.min.y as i32 + gy as i32 + oy;
                    blend_px(rgba, px, py, rgb, cov * alpha);
                });
            }
            cursor_x += adv;
        }
    };

    // Borderless native cinema typography: soft drop-shadow, 8-way dark outline, crisp warm-white fill.
    let mut cur_y = y0 as f32;
    for line in &lines {
        draw_line_pass(line, cur_y, stroke_r, stroke_r + 1, [4.0, 6.0, 10.0], 0.65);
        for oy in -stroke_r..=stroke_r {
            for ox in -stroke_r..=stroke_r {
                if ox == 0 && oy == 0 {
                    continue;
                }
                if ox * ox + oy * oy <= stroke_r * stroke_r + 1 {
                    draw_line_pass(line, cur_y, ox, oy, [6.0, 10.0, 16.0], 0.92);
                }
            }
        }
        draw_line_pass(line, cur_y, 0, 0, [244.0, 247.0, 250.0], 1.0);
        cur_y += line_h as f32;
    }
}

/// a binary PPM's picture, P6 w/ 8 bit channels
fn read_ppm(bytes: &[u8]) -> Option<zakuro_core::camera::Picture> {
    // magic, width, height and max value split by whitespace, then one more and the pixels
    let mut fields = Vec::new();
    let mut at = 0;
    while fields.len() < 4 {
        while bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        let start = at;
        while !bytes.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        fields.push(std::str::from_utf8(&bytes[start..at]).ok()?);
    }
    let (width, height): (u32, u32) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
    if fields[0] != "P6" || fields[3] != "255" {
        return None;
    }
    let rgb = bytes.get(at + 1..at + 1 + (width * height * 3) as usize)?.to_vec();
    Some(zakuro_core::camera::Picture { width, height, rgb, fit: zakuro_core::camera::Fit::Whole })
}

/// a file in the system temp dir, /tmp on linux
fn temp(name: &str) -> String {
    std::env::temp_dir().join(name).display().to_string()
}

/// parses `frame:BUTTON[+BUTTON...]` entries separated by commas
/// @XxY touches the bottom screen at X, Y, CUP CDOWN CLEFT CRIGHT push the circle pad and CSUP CSDOWN CSLEFT CSRIGHT the C stick
fn parse_input_script(spec: &str) -> Vec<(u64, PadState, Option<(u16, u16)>)> {
    spec.split(',')
        .filter_map(|entry| {
            let (frame, buttons) = entry.trim().split_once(':')?;
            let mut touch = None;
            let buttons = buttons.split('+').try_fold(PadState::empty(), |held, name| {
                if let Some((x, y)) = name.trim().strip_prefix('@').and_then(|at| at.split_once('x')) {
                    touch = Some((x.parse().ok()?, y.parse().ok()?));
                    return Some(held);
                }
                let button = match name.trim().to_ascii_uppercase().as_str() {
                    "A" => PadState::A,
                    "B" => PadState::B,
                    "X" => PadState::X,
                    "Y" => PadState::Y,
                    "L" => PadState::L,
                    "R" => PadState::R,
                    "START" => PadState::START,
                    "SELECT" => PadState::SELECT,
                    "UP" => PadState::UP,
                    "DOWN" => PadState::DOWN,
                    "LEFT" => PadState::LEFT,
                    "RIGHT" => PadState::RIGHT,
                    "CUP" => PadState::CIRCLE_UP,
                    "CDOWN" => PadState::CIRCLE_DOWN,
                    "CLEFT" => PadState::CIRCLE_LEFT,
                    "CRIGHT" => PadState::CIRCLE_RIGHT,
                    "CSUP" => PadState::C_STICK_UP,
                    "CSDOWN" => PadState::C_STICK_DOWN,
                    "CSLEFT" => PadState::C_STICK_LEFT,
                    "CSRIGHT" => PadState::C_STICK_RIGHT,
                    "ZL" => PadState::ZL,
                    "ZR" => PadState::ZR,
                    other => {
                        eprintln!("unknown button '{other}' in ZAKURO_INPUT");
                        return None;
                    }
                };
                Some(held | button)
            })?;
            Some((frame.trim().parse().ok()?, buttons, touch))
        })
        .collect()
}

/// a 16 bit stereo WAV at the DSP's rate
fn write_wav(path: &str, samples: &[[i16; 2]]) -> std::io::Result<()> {
    let rate = zakuro_core::AUDIO_SAMPLE_RATE.round() as u32;
    let data = (samples.len() * 4) as u32;
    let mut bytes = Vec::with_capacity(44 + data as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&(rate * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for [left, right] in samples {
        bytes.extend_from_slice(&left.to_le_bytes());
        bytes.extend_from_slice(&right.to_le_bytes());
    }
    std::fs::write(path, bytes)
}

/// a mic that only hears its sound between some frames (silence otherwise) and says when the title starts and stops sampling
struct Between {
    heard: Box<dyn zakuro_core::microphone::Microphone>,
    frames: Option<std::ops::Range<u64>>,
    frame: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl zakuro_core::microphone::Microphone for Between {
    fn sampling(&mut self, on: bool) {
        let frame = self.frame.load(std::sync::atomic::Ordering::Relaxed);
        println!("frame {frame}: the title {} sampling", if on { "starts" } else { "stops" });
        self.heard.sampling(on);
    }

    fn read(&mut self, rate: f64, out: &mut [f32]) {
        let frame = self.frame.load(std::sync::atomic::Ordering::Relaxed);
        if self.frames.as_ref().is_none_or(|frames| frames.contains(&frame)) {
            self.heard.read(rate, out);
        } else {
            out.fill(0.0);
        }
    }
}
