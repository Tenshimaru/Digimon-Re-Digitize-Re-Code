//! turns a ROM into a running process

use zakuro_common::memory_map::*;
use zakuro_common::ConsoleModel;
use zakuro_fs::{MemoryType, Title};

use crate::memory::{self, MemoryState, Permission};
use crate::{Config, System};

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Fs(#[from] zakuro_fs::FsError),
    #[error("the code image is too small for the segments the exheader describes")]
    ShortCodeImage,
}

/// is a title id the same game's, its update's or its DLC's (they share the low half)
fn same_game(title_id: u64, program_id: u64) -> bool {
    title_id & 0xFFFF_FFFF == program_id & 0xFFFF_FFFF
}

/// runs the title w/ the update at path if it's the title's, says whether it is
pub fn attach_update(title: &mut Title, path: &std::path::Path) -> bool {
    match zakuro_fs::Update::load(path) {
        Ok(update) if same_game(update.title_id, title.program_id()) => {
            log::info!("the update to v{} from {}", zakuro_fs::version_name(update.version), path.display());
            title.attach_update(update);
            true
        }
        Ok(update) => {
            log::warn!("{} updates {:016X}, not this game, it is left out", path.display(), update.title_id);
            false
        }
        Err(error) => {
            log::warn!("the update {} can't be read, {error}, playing without it", path.display());
            false
        }
    }
}

/// the DLC at paths that belongs to the title
fn load_dlc(title: &Title, paths: &[std::path::PathBuf]) -> Vec<zakuro_fs::Dlc> {
    let mut found = Vec::new();
    for path in paths {
        match zakuro_fs::Dlc::load(path) {
            Ok(dlc) if same_game(dlc.title_id, title.program_id()) => {
                let held = dlc.contents.iter().filter(|content| content.offset.is_some()).count();
                log::info!("DLC v{} from {}, {held} of its {} contents", zakuro_fs::version_name(dlc.version), path.display(), dlc.contents.len());
                found.push(dlc);
            }
            Ok(dlc) => log::warn!("{} is DLC of {:016X}, not this game, it is left out", path.display(), dlc.title_id),
            Err(error) => log::warn!("the DLC {} can't be read, {error}, playing without it", path.display()),
        }
    }
    found
}

/// the main thread's stack ends where the shared memory region starts, like the retail kernel does
const STACK_TOP: u32 = SHARED_MEMORY_VADDR;

/// Digimon World Re:Digitize Decode (P10_EXE) program ID
const DECODE_PROGRAM_ID: u64 = 0x0004_0000_000A_FC00;
/// dedicated 64 KiB (16 pages) resident guest RW scratch arena right below HEAP_VADDR (0x0800_0000)
pub const SCRATCH_ARENA_SIZE: u32 = 0x0001_0000;
pub const SCRATCH_ARENA_VADDR: u32 = HEAP_VADDR - SCRATCH_ARENA_SIZE;

pub fn load(path: impl AsRef<std::path::Path>, mut config: Config) -> Result<System, LoadError> {
    let mut title = Title::load(path)?;
    log::info!("loaded {}", title.describe());
    let updated = config.update.as_ref().is_some_and(|update| attach_update(&mut title, update));
    crate::mods::lay(&mut title, config.data_dir.as_deref());
    let dlc = load_dlc(&title, &config.dlc);

    let exheader = &title.exheader;
    let app_bytes = exheader.system_mode.application_memory();
    let region = match exheader.memory_type {
        MemoryType::Application => memory::MemoryRegion::Application,
        MemoryType::System => memory::MemoryRegion::System,
        MemoryType::Base => memory::MemoryRegion::Base,
    };

    // a title marked new 3DS only has to run as one, and a new 3DS is one all the way thru
    if title.ncch.platform() == 2 {
        config.new3ds = true;
    }
    if config.new3ds {
        config.model = ConsoleModel::New3ds;
    }

    // the console's region follows the title's, so a european or japanese dump finds its localized files instead of the americas'
    config.region = crate::services::cfg::region_for_product_code(&title.ncch.product_code);

    let mut system = System::new(config);
    system.dlc = dlc;
    if let Some(data_dir) = &system.config.data_dir {
        let path = crate::cheats::path(data_dir, title.program_id());
        system.cheats = crate::cheats::load(&path);
        let on = system.cheats.iter().filter(|cheat| cheat.enabled).count();
        if !system.cheats.is_empty() {
            log::info!("{} cheats in {}, {on} of them on", system.cheats.len(), path.display());
        }
    }
    let build = crate::enhancements::build(&title);
    let on = system.config.enhancements.get(&title.program_id()).cloned().unwrap_or_default();
    let enhancements = crate::enhancements::cheats(title.program_id(), &build, &on);
    if !enhancements.is_empty() {
        let on: Vec<&str> = enhancements.iter().filter(|cheat| cheat.enabled).map(|cheat| cheat.name.as_str()).collect();
        log::info!("{} enhancements for this build, {build}, on: {}", enhancements.len(), if on.is_empty() { "none".to_owned() } else { on.join(", ") });
    }
    system.cheats.extend(enhancements);
    system.memory = memory::Memory::new(system.config.new3ds, app_bytes);
    system.kernel = crate::kernel::Kernel::new(
        title.program_id(),
        region,
        linear_heap_base(exheader.kernel_version),
    );
    system.kernel.shared_device_memory = exheader.shared_device_memory;

    map_special_pages(&mut system, app_bytes);
    let modded = map_code(&mut system, &title)?;
    map_stack(&mut system, exheader.stack_size);
    map_scratch_arena(&mut system, title.program_id());

    system.kernel.heap_top = HEAP_VADDR;

    // the main thread starts at the beginning of .text
    let entry = exheader.text.address;
    let priority = exheader.main_thread_priority as u32;
    let main = system.kernel.create_thread(
        "main",
        entry,
        STACK_TOP,
        0,
        priority,
        exheader.ideal_processor as i32,
    );
    system.map_tls_page(main);
    system.kernel.reschedule_pending = true;

    log::info!(
        "entry 0x{entry:08X}, stack top 0x{STACK_TOP:08X}, priority {priority}, {} MiB app memory",
        app_bytes / (1024 * 1024)
    );

    if let Some(linked) = &system.config.linked {
        if linked.program_id() != title.program_id() {
            log::warn!(
                "the code linked in is for title {:016X}, not {:016X}, interpreting everything",
                linked.program_id(),
                title.program_id()
            );
        } else {
            match crate::recompiled::Library::linked(linked) {
                // code a mod or the update changed would keep running as recompiled and crash where the update moved stuff
                Ok(library) if (modded || updated) && !library.checks_itself() => log::warn!(
                    "{} changed the game's code and the linked module lacks per-function origin hashes, falling back to interpreter",
                    if modded { "a mod" } else { "the update" }
                ),
                Ok(mut library) => {
                    log::info!("running the recompiled code linked in, {}", library.describe());
                    let stale = library.check(&mut system.memory);
                    if stale > 0 {
                        log::warn!(
                            "{stale} functions changed since the game was recompiled, by a mod or in another version of the game, they run in the interpreter"
                        );
                    }
                    system.recompiled = Some(library);
                }
                Err(error) => log::warn!("could not use the code linked in, {error}, interpreting everything"),
            }
        }
    } else if let Some(path) = system.config.recompiled.clone().or_else(|| installed(&system, &title)) {
        let path = if path.is_dir() { path.join(recomp_abi::library_name(title.program_id())) } else { path };
        match crate::recompiled::Library::open(&path) {
            // code a mod or the update changed would keep running as recompiled
            // a lib that can't tell is older than recompiling w/ the update, it was made from the game w/o it
            Ok(library) if (modded || updated) && !library.checks_itself() => log::warn!(
                "{} changed the game's code and {} can't tell where, which code recompiled again can, interpreting everything",
                if modded { "a mod" } else { "the update" },
                path.display()
            ),
            Ok(mut library) => {
                log::info!("running recompiled code from {}, {}", path.display(), library.describe());
                if library.outdated() {
                    log::warn!("recompiled module {} uses an older ABI generation; rebuild it to enable the latest runtime features", path.display());
                }
                let stale = library.check(&mut system.memory);
                if stale > 0 {
                    log::warn!(
                        "{stale} functions changed since the game was recompiled, by a mod or in another version of the game, they run in the interpreter"
                    );
                }
                system.recompiled = Some(library);
                let text = exheader_text(&title);
                system.hints = Some(crate::hints::Hints::new(&path, text));
            }
            Err(error) => log::warn!("could not load {}, {error}, interpreting everything", path.display()),
        }
    }

    let shader_cache_dir = std::env::var_os("DECODE_SHADER_CACHE_DIR")
        .or_else(|| std::env::var_os("ZAKURO_SHADER_CACHE_DIR"))
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| system.config.data_dir.as_ref().map(|dir| dir.join("cache").join("shaders")));
    if let Some(cache_dir) = &shader_cache_dir {
        system.gpu.set_shader_cache_dir(cache_dir);
    }

    let mut on_gpu = false;
    if system.config.hardware_renderer {
        match system.gpu.enable_hardware_renderer(system.config.resolution, system.config.device.clone(), Some(title.program_id())) {
            Ok(name) => {
                log::info!("drawing on {name} through Vulkan");
                on_gpu = true;
                if let Some((shader_path, shader_bytes)) = read_romfs_shader_pack(&title) {
                    let prewarmed = system.gpu.prewarm_dvlb_pack(&shader_bytes);
                    log::info!(
                        "prewarmed {prewarmed} AOT shaders from romfs:/{shader_path} ({} bytes)",
                        shader_bytes.len()
                    );
                }
            }
            Err(error) => log::warn!("{error}, drawing in software"),
        }
    }
    if system.config.interpolate {
        match system.set_interpolation(true) {
            true => log::info!("frame interpolation on"),
            false => log::warn!("frame interpolation takes the 3D drawn on the GPU and shown with Vulkan, it is off"),
        }
    }
    let decode_vanilla = std::env::var("DECODE_VANILLA").is_ok_and(|v| {
        let t = v.trim();
        !t.is_empty() && t != "0" && !t.eq_ignore_ascii_case("false")
    });
    let no_texpack = std::env::var("DECODE_NO_TEXPACK").is_ok_and(|v| {
        let t = v.trim();
        t == "1" || t.eq_ignore_ascii_case("true")
    });
    if let Some(data_dir) = system.config.data_dir.as_deref().filter(|_| system.config.texture_packs && !decode_vanilla) {
        zakuro_gpu::pack::sync_variants_from_env();
        let mut tex_dirs: Vec<std::path::PathBuf> = Vec::new();
        if crate::mods::rearise_mod_enabled_in(data_dir) {
            let ra_tex = crate::mods::rearise_mod_dir(data_dir).join("textures");
            if ra_tex.is_dir() {
                tex_dirs.push(ra_tex);
            }
        }
        if !no_texpack {
            tex_dirs.push(crate::mods::textures(data_dir, title.program_id()));
        }
        let refs: Vec<&std::path::Path> = tex_dirs.iter().map(std::path::PathBuf::as_path).collect();
        if !on_gpu {
            if refs.iter().any(|d| std::fs::read_dir(d).is_ok_and(|mut entries| entries.next().is_some())) {
                log::warn!("texture packs need the 3D drawn on the GPU, leaving them out");
            }
        } else if let Some(pack) = zakuro_gpu::pack::Pack::open_dirs(&refs) {
            system.gpu.set_texture_pack(Some(std::sync::Arc::new(pack)));
        }
    }

    system.title = Some(title);
    Ok(system)
}

/// Resolves `library/shaders.bin` (or any fallback `shaders.bin`) from LayeredFS mods,
/// an attached title update, or the base title's RomFS ahead of frame 0.
fn read_romfs_shader_pack(title: &Title) -> Option<(String, Vec<u8>)> {
    if let Some(layered) = title.layered.as_ref() {
        let modded = layered.modded_files(|path| {
            path.eq_ignore_ascii_case("library/shaders.bin")
                || path
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case("shaders.bin"))
        });
        if let Some(exact) = modded
            .iter()
            .find(|(p, b)| p.eq_ignore_ascii_case("library/shaders.bin") && !b.is_empty())
        {
            return Some(exact.clone());
        }
        if let Some(fallback) = modded.into_iter().find(|(_, b)| !b.is_empty()) {
            return Some(fallback);
        }
    }

    if let Some(update) = title.update() {
        if let Some(found) = read_romfs_shader_pack_from_single_title(&update.title) {
            return Some(found);
        }
    }

    read_romfs_shader_pack_from_single_title(title)
}

fn read_romfs_shader_pack_from_single_title(title: &Title) -> Option<(String, Vec<u8>)> {
    let romfs = title.romfs.as_ref()?;
    if let Ok(entry) = romfs.lookup("library/shaders.bin") {
        if entry.data_size > 0 {
            if let Some(bytes) = title.read_romfs(&entry, 0, entry.data_size as usize) {
                return Some(("library/shaders.bin".to_owned(), bytes.to_vec()));
            }
        }
    }

    let root = romfs.root().ok()?;
    let mut stack = vec![(String::new(), root)];
    while let Some((prefix, dir)) = stack.pop() {
        for (_, file) in romfs.files(&dir) {
            if file.name.eq_ignore_ascii_case("shaders.bin") && file.data_size > 0 {
                let rel_path = if prefix.is_empty() {
                    file.name.clone()
                } else {
                    format!("{prefix}/{}", file.name)
                };
                if let Some(bytes) = title.read_romfs(&file, 0, file.data_size as usize) {
                    return Some((rel_path, bytes.to_vec()));
                }
            }
        }
        for (_, sub) in romfs.subdirs(&dir).into_iter().rev() {
            let next_prefix = if sub.name.is_empty() {
                prefix.clone()
            } else if prefix.is_empty() {
                sub.name.clone()
            } else {
                format!("{prefix}/{}", sub.name)
            };
            stack.push((next_prefix, sub));
        }
    }
    None
}

/// swaps a running game to the lib at path 3dsrecomp just built, between two steps while no recompiled code runs
/// the old lib goes first so the new file is the one loaded even where it took the old one's place
/// then the new one gets checked against memory and told where loaded modules are, like at boot
/// the game carries on from where it was, an error says why it can't
pub fn swap_recompiled(system: &mut System, path: &std::path::Path) -> Result<(), String> {
    if system.config.linked.is_some() || !system.config.find_recompiled {
        return Err("the game runs code linked in, or a library given to it, or nothing but the interpreter".to_owned());
    }
    let title = system.title.as_ref().ok_or("no game is running")?;
    let text = exheader_text(title);
    if let Some(hints) = &mut system.hints {
        hints.save();
    }
    system.hints = None;
    system.recompiled = None;
    let mut library = crate::recompiled::Library::open(path).map_err(|error| format!("could not load {}, {error}", path.display()))?;
    if !library.checks_itself() {
        let modded = crate::mods::code(title, system.config.data_dir.as_deref()).is_ok_and(|(_, modded)| modded);
        if modded || title.update().is_some() {
            let what = if modded { "a mod" } else { "the update" };
            return Err(format!("{what} changed the game's code and {} can't tell where", path.display()));
        }
    }
    log::info!("running recompiled code from {} from here on, {}", path.display(), library.describe());
    let stale = library.check(&mut system.memory);
    if stale > 0 {
        log::warn!("{stale} functions changed since the game was recompiled, by a mod or in another version of the game, they run in the interpreter");
    }
    for module in &system.cro.modules {
        library.place(&module.name, module.base, &mut system.memory);
    }
    system.hints = Some(crate::hints::Hints::new(path, text));
    system.recompiled = Some(library);
    Ok(())
}

/// where the exe's code is
fn exheader_text(title: &Title) -> std::ops::Range<u32> {
    let text = &title.exheader.text;
    text.address..text.address + text.num_pages * PAGE_SIZE
}

/// the lib `3dsrecomp build` installed for the title, when the system should look for one
fn installed(system: &System, title: &Title) -> Option<std::path::PathBuf> {
    if !system.config.find_recompiled {
        return None;
    }
    let found = recomp_abi::installed(title.program_id());
    if found.is_none() {
        log::info!(
            "no recompiled module installed for {:016X}; running interpreter fallback",
            title.program_id()
        );
    }
    found
}

fn map_special_pages(system: &mut System, app_bytes: u32) {
    let model = system.config.model;
    let app_mem_type = system.title.as_ref().map_or(0, |t| {
        t.exheader.system_mode as u32
    });
    let sys = system
        .memory
        .phys
        .region_size(memory::MemoryRegion::System);
    let base = system.memory.phys.region_size(memory::MemoryRegion::Base);

    memory::config::init_config_mem(
        system.memory.phys.config_mem_mut(),
        model,
        app_mem_type,
        app_bytes,
        sys,
        base,
    );
    let slider = system.config.slider_3d;
    let clock = system.boot_clock;
    memory::config::init_shared_page(system.memory.phys.shared_page_mut(), model, slider, clock);

    // both pages are readonly to the guest and live in AXI WRAM
    system.memory.map(
        CONFIG_MEM_VADDR,
        AXI_WRAM_PADDR,
        CONFIG_MEM_SIZE,
        Permission::READ,
        MemoryState::Static,
    );
    system.memory.map(
        SHARED_PAGE_VADDR,
        AXI_WRAM_PADDR + (SHARED_PAGE_VADDR - CONFIG_MEM_VADDR),
        SHARED_PAGE_SIZE,
        Permission::READ,
        MemoryState::Static,
    );

    // VRAM gets mapped into every process
    system.memory.map(
        VRAM_VADDR,
        VRAM_PADDR,
        VRAM_SIZE,
        Permission::RW,
        MemoryState::Static,
    );
    // so does the DSP's memory
    system.memory.map(
        DSP_RAM_VADDR,
        DSP_RAM_PADDR,
        DSP_RAM_SIZE,
        Permission::RW,
        MemoryState::Static,
    );
}

/// maps the code segments, says whether a mod changed them
fn map_code(system: &mut System, title: &Title) -> Result<bool, LoadError> {
    let (code, modded) = crate::mods::code(title, system.config.data_dir.as_deref())?;
    let exheader = &title.exheader;

    let segments = [
        (".text", exheader.text, Permission::RX, 0u32),
        (
            ".rodata",
            exheader.rodata,
            Permission::READ,
            exheader.text.num_pages * PAGE_SIZE,
        ),
        (
            ".data",
            exheader.data,
            Permission::RW,
            (exheader.text.num_pages + exheader.rodata.num_pages) * PAGE_SIZE,
        ),
    ];

    for (name, info, permission, source_offset) in segments {
        if info.num_pages == 0 {
            continue;
        }
        let mapped_size = info.num_pages * PAGE_SIZE;
        let block = system
            .memory
            .phys
            .allocate_top(system.kernel.memory_region, mapped_size)
            .expect("FCRAM for a code segment");
        system.memory.map(
            info.address,
            block.addr,
            mapped_size,
            permission,
            MemoryState::Code,
        );

        // zero the whole mapped region first so the padding between the real size and the page aligned one is defined
        system.memory.zero_physical(block.addr, mapped_size);

        let start = source_offset as usize;
        let end = start + info.size as usize;
        code.get(start..end).ok_or(LoadError::ShortCodeImage)?;
        // the image's bytes to the end of the segment's pages like the console loads them, a mod's code included in the padding
        // writes go to physical memory, .text and .rodata are about to show up to the guest w/o write permission
        let paged = &code[start..code.len().min(start + mapped_size as usize)];
        system.memory.write_physical(block.addr, paged);

        log::debug!(
            "mapped {name} at 0x{:08X}, 0x{:X} bytes in 0x{mapped_size:X}",
            info.address,
            info.size
        );
    }

    // BSS starts right where .data's bytes end in the rest of its last page, zeroed, what doesn't fit gets its own pages
    let bss_start = exheader.data.address + exheader.data.num_pages * PAGE_SIZE;
    let bss_end = exheader.data.address + exheader.data.size + exheader.bss_size;
    if bss_end > bss_start {
        let bss_size = zakuro_common::bits::align_up(bss_end - bss_start, PAGE_SIZE);
        let block = system
            .memory
            .phys
            .allocate_top(system.kernel.memory_region, bss_size)
            .expect("FCRAM for BSS");
        system.memory.map(
            bss_start,
            block.addr,
            bss_size,
            Permission::RW,
            MemoryState::Private,
        );
        system.memory.zero_physical(block.addr, bss_size);
        log::debug!("mapped .bss at 0x{bss_start:08X}, 0x{bss_size:X} bytes");
        // the image runs on past .data's pages into the BSS flat, like Luma3DS and Citra lay it
        // where Magikoopa mods put their code, in a BSS their exheader.bin makes bigger
        let past_data = ((exheader.text.num_pages + exheader.rodata.num_pages + exheader.data.num_pages) * PAGE_SIZE) as usize;
        if let Some(tail) = code.get(past_data..).filter(|tail| !tail.is_empty()) {
            let fits = tail.len().min(bss_size as usize);
            system.memory.write_physical(block.addr, &tail[..fits]);
            log::info!("0x{fits:X} bytes of code past .data, from a mod, are in the BSS at 0x{bss_start:08X}");
            if fits < tail.len() {
                log::warn!("0x{:X} bytes of a mod's code reach past the BSS and are left out", tail.len() - fits);
            }
        }
    }

    Ok(modded)
}

fn map_stack(system: &mut System, stack_size: u32) {
    let size = zakuro_common::bits::align_up(stack_size.max(0x4000), PAGE_SIZE);
    let base = STACK_TOP - size;
    let block = system
        .memory
        .phys
        .allocate_top(system.kernel.memory_region, size)
        .expect("FCRAM for the main stack");
    system.memory.map(
        base,
        block.addr,
        size,
        Permission::RW,
        MemoryState::Locked,
    );
    system.memory.zero_physical(block.addr, size);
    log::debug!("mapped the main stack at 0x{base:08X}, 0x{size:X} bytes");
}

fn should_map_scratch_arena(program_id: u64) -> bool {
    match std::env::var("ZAKURO_SCRATCH_ARENA") {
        Ok(value) => {
            let trimmed = value.trim();
            !trimmed.is_empty()
                && trimmed != "0"
                && !trimmed.eq_ignore_ascii_case("false")
                && !trimmed.eq_ignore_ascii_case("off")
        }
        Err(_) => same_game(program_id, DECODE_PROGRAM_ID),
    }
}

fn map_scratch_arena(system: &mut System, program_id: u64) {
    if !should_map_scratch_arena(program_id) {
        return;
    }
    let arena_end = SCRATCH_ARENA_VADDR as u64 + SCRATCH_ARENA_SIZE as u64;
    let overlaps = system.memory.mappings().any(|m| {
        (m.base as u64) < arena_end && (SCRATCH_ARENA_VADDR as u64) < m.base as u64 + m.size as u64
    });
    if overlaps {
        log::warn!(
            "scratch arena region 0x{SCRATCH_ARENA_VADDR:08X}..0x{arena_end:08X} is already mapped, skipping"
        );
        return;
    }
    let Some(block) = system
        .memory
        .phys
        .allocate_top(system.kernel.memory_region, SCRATCH_ARENA_SIZE)
    else {
        log::warn!("insufficient FCRAM for 64 KiB scratch arena at 0x{SCRATCH_ARENA_VADDR:08X}");
        return;
    };
    system.memory.map(
        SCRATCH_ARENA_VADDR,
        block.addr,
        SCRATCH_ARENA_SIZE,
        Permission::RW,
        MemoryState::Private,
    );
    system.memory.zero_physical(block.addr, SCRATCH_ARENA_SIZE);
    log::info!(
        "mapped 64 KiB guest RW scratch arena at 0x{SCRATCH_ARENA_VADDR:08X}..0x{arena_end:08X}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the test game's id, no real game has it
    const PROGRAM_ID: u64 = 0x0004_0000_0FF3_DE01;

    fn put(out: &mut [u8], at: usize, bytes: &[u8]) {
        out[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// writes a decrypted .cxi whose code is all text and has no RomFS
    fn rom(test: &str, code: &[u8]) -> std::path::PathBuf {
        // NCCH header, exheader after it, ExeFS at 0x600 w/ .code as its only file
        let mut out = vec![0; 0x800];
        put(&mut out, 0x100, b"NCCH");
        put(&mut out, 0x118, &PROGRAM_ID.to_le_bytes());
        out[0x18F] = 0x04;
        put(&mut out, 0x1A0, &3u32.to_le_bytes());
        put(&mut out, 0x210, &[0x0010_0000, 1, code.len() as u32].map(u32::to_le_bytes).concat());
        put(&mut out, 0x600, b".code");
        put(&mut out, 0x60C, &(code.len() as u32).to_le_bytes());
        out.extend_from_slice(code);
        let path = std::env::temp_dir().join(format!("zakuro-loader-{}-{test}.cxi", std::process::id()));
        std::fs::write(&path, out).unwrap();
        path
    }

    /// a mod's code past .data, in a BSS its exheader.bin grows, is in memory once the game loads, like Magikoopa mods put it
    #[test]
    fn code_a_mod_puts_past_data_lands_in_the_bss() {
        let rom = rom("bss-code", &[0; 8]);
        let data_dir = std::env::temp_dir().join(format!("zakuro-loader-{}-bss-code", std::process::id()));
        let mods = crate::mods::dir(&data_dir, PROGRAM_ID);
        std::fs::create_dir_all(&mods).unwrap();
        // the text in one page, then two BSS pages right after
        let mut exheader = vec![0; 0x400];
        put(&mut exheader, 0x10, &[0x0010_0000u32, 1, 8].map(u32::to_le_bytes).concat());
        put(&mut exheader, 0x20, &[0x0010_1000u32, 0, 0].map(u32::to_le_bytes).concat());
        put(&mut exheader, 0x30, &[0x0010_1000u32, 0, 0].map(u32::to_le_bytes).concat());
        put(&mut exheader, 0x3C, &0x2000u32.to_le_bytes());
        std::fs::write(mods.join("exheader.bin"), &exheader).unwrap();
        // the text, a stub in its padding, and code past it
        let mut code = vec![0; 0x1000];
        put(&mut code, 0x800, &[0x22; 4]);
        code.extend_from_slice(&[0x11; 16]);
        std::fs::write(mods.join("code.bin"), &code).unwrap();

        let config = Config { data_dir: Some(data_dir.clone()), ..Config::default() };
        let mut system = load(&rom, config).unwrap();
        let mut read = [0; 16];
        system.memory.read_bytes(0x0010_1000, &mut read);
        assert_eq!(read, [0x11; 16]);
        let mut stub = [0; 4];
        system.memory.read_bytes(0x0010_0800, &mut stub);
        assert_eq!(stub, [0x22; 4]);

        std::fs::remove_dir_all(data_dir).unwrap();
        std::fs::remove_file(rom).unwrap();
    }

    /// a game given its update runs the update's code and has its DLC, an update or DLC of another game gets left out
    #[test]
    fn a_game_runs_with_its_update_and_dlc() {
        use zakuro_fs::testing::{cia, ncch, write};
        let update_id = PROGRAM_ID & 0xFFFF_FFFF | 0x0004_000E_0000_0000;
        let dlc_id = PROGRAM_ID & 0xFFFF_FFFF | 0x0004_008C_0000_0000;
        let game = write("loader-update", "game.cxi", &ncch(PROGRAM_ID, Some(&[1; 8]), &[]));
        let update = write("loader-update", "update.cia", &cia(update_id, 0x10, &[(0, Some(&ncch(update_id, Some(&[2; 12]), &[])))]));
        let dlc = write("loader-update", "dlc.cia", &cia(dlc_id, 1, &[(0, Some(&ncch(dlc_id, None, &[("d.bin", b"y")])))]));
        let other = write("loader-update", "other.cia", &cia(0x0004_008C_0000_0001, 1, &[(0, Some(&ncch(0x0004_008C_0000_0001, None, &[])))]));

        let config = Config { update: Some(update.clone()), dlc: vec![dlc.clone(), other.clone()], ..Config::default() };
        let mut system = load(&game, config).unwrap();
        let mut code = [0; 12];
        system.memory.read_bytes(0x0010_0000, &mut code);
        assert_eq!(code, [2; 12]);
        assert!(system.title.as_ref().unwrap().update().is_some());
        assert_eq!(system.dlc.iter().map(|dlc| dlc.title_id).collect::<Vec<_>>(), vec![dlc_id]);

        for path in [game, update, dlc, other] {
            std::fs::remove_file(path).unwrap();
        }
    }

    /// a game w/ an enhancement for its build has it among its cheats, on when the player turned it on
    /// and an old kernel's game gets its linear heap at 0x14000000
    #[test]
    fn a_game_has_the_enhancements_for_its_build() {
        use zakuro_fs::testing::{ncch, write};
        const SM3DL: u64 = 0x0004_0000_0005_4000;
        let game = write("loader-enhancements", "game.cxi", &ncch(SM3DL, Some(&[1; 8]), &[]));
        let enhancements = [(SM3DL, vec!["60 FPS".to_owned()])].into_iter().collect();
        let system = load(&game, Config { enhancements, ..Config::default() }).unwrap();
        let fps = system.cheats.iter().find(|cheat| cheat.builtin).unwrap();
        assert_eq!(fps.name, "60 FPS");
        assert!(fps.enabled);
        assert_eq!(system.kernel.linear_base, LINEAR_HEAP_VADDR_OLD3DS);

        let system = load(&game, Config::default()).unwrap();
        assert!(!system.cheats.iter().find(|cheat| cheat.builtin).unwrap().enabled);
        std::fs::remove_file(game).unwrap();
    }

    #[test]
    fn decode_title_maps_64kib_zeroed_rw_scratch_arena_below_heap() {
        use zakuro_fs::testing::{ncch, write};
        let game = write("loader-decode-arena", "decode.cxi", &ncch(DECODE_PROGRAM_ID, Some(&[0xEA, 0xFF, 0xFF, 0xFE, 0, 0, 0, 0]), &[]));
        let mut system = load(&game, Config::default()).unwrap();
        let mapping = system.memory.mapping_at(SCRATCH_ARENA_VADDR).expect("64 KiB scratch arena mapped at 0x07FF0000");
        assert_eq!(mapping.base, 0x07FF_0000);
        assert_eq!(mapping.size, 0x0001_0000);
        assert_eq!(mapping.permission, Permission::RW);
        assert_eq!(mapping.state, MemoryState::Private);
        assert!(system.memory.mapping_at(HEAP_VADDR).is_none());

        let mut buf = vec![0xAAu8; SCRATCH_ARENA_SIZE as usize];
        system.memory.read_bytes(SCRATCH_ARENA_VADDR, &mut buf);
        assert!(buf.iter().all(|&b| b == 0), "scratch arena must be zero-filled");

        let probe = [0x44u8, 0x45, 0x43, 0x4F];
        system.memory.write_bytes(0x07FF_FFF0, &probe);
        let mut check = [0u8; 4];
        system.memory.read_bytes(0x07FF_FFF0, &mut check);
        assert_eq!(check, probe);

        std::fs::remove_file(game).unwrap();
    }

    #[test]
    fn romfs_shader_pack_probing_finds_library_and_fallback_shaders_bin() {
        use zakuro_fs::testing::{ncch, write};

        let primary_rom = write(
            "loader-shaders-primary",
            "decode.cxi",
            &ncch(
                DECODE_PROGRAM_ID,
                Some(&[0xEA, 0xFF, 0xFF, 0xFE, 0, 0, 0, 0]),
                &[("library/shaders.bin", b"MARV_PRIMARY")],
            ),
        );
        let primary_title = Title::load(&primary_rom).unwrap();
        let (path, bytes) = read_romfs_shader_pack(&primary_title).expect("library/shaders.bin found");
        assert_eq!(path, "library/shaders.bin");
        assert_eq!(bytes, b"MARV_PRIMARY");

        let fallback_rom = write(
            "loader-shaders-fallback",
            "other.cxi",
            &ncch(
                PROGRAM_ID,
                Some(&[0xEA, 0xFF, 0xFF, 0xFE, 0, 0, 0, 0]),
                &[("assets/gpu/shaders.bin", b"DVLB_FALLBACK")],
            ),
        );
        let fallback_title = Title::load(&fallback_rom).unwrap();
        let (fb_path, fb_bytes) = read_romfs_shader_pack(&fallback_title).expect("fallback shaders.bin found");
        assert_eq!(fb_path, "assets/gpu/shaders.bin");
        assert_eq!(fb_bytes, b"DVLB_FALLBACK");

        std::fs::remove_file(primary_rom).unwrap();
        std::fs::remove_file(fallback_rom).unwrap();
    }
}
