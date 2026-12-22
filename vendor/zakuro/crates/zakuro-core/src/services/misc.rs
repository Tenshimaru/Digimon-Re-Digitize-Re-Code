//! lil services that only need a handful of commands to keep a title moving

use zakuro_common::result::errors;

use crate::kernel::ipc::{CommandBuffer, Descriptor, Header};
use crate::System;

/// what am answers for a title that isn't installed
const TITLE_NOT_FOUND: u32 = 0xD8A0_83FA;

pub fn handle(
    system: &mut System,
    buffer: &CommandBuffer,
    header: Header,
    service: &str,
) -> bool {
    let command = header.command_id();
    match service {
        // power and shell state
        "ptm:u" | "ptm:s" | "ptm:sysm" | "ptm:play" => match command {
            // GetAdapterState, 1 = plugged in / GetShellState, 1 = open
            0x0005 | 0x0006 => {
                buffer.reply(&mut system.memory, command, &[1]);
                true
            }
            // GetBatteryLevel, 5 = full
            0x0007 => {
                buffer.reply(&mut system.memory, command, &[5]);
                true
            }
            // GetBatteryChargeState, not charging
            0x0008 => {
                buffer.reply(&mut system.memory, command, &[0]);
                true
            }
            // GetPedometerState / GetTotalStepCount
            0x0009 | 0x000C => {
                buffer.reply(&mut system.memory, command, &[0]);
                true
            }
            // GetStepHistory(hours, start time, buffer), no steps in any of those hours (couch potato again)
            0x000B => {
                let hours = buffer.get(&mut system.memory, 1).min(0x8000);
                let pointer = buffer.get(&mut system.memory, 5);
                system.memory.write_bytes(pointer, &vec![0; hours as usize * 2]);
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            _ => false,
        },

        // SSL works w/o a network, its connections don't
        "ssl:C" => match command {
            // Initialize(process id), Pokémon Ultra Sun and Moon set it up when saving and stop when it fails
            0x0001 => {
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            // GenerateRandomData(size, buffer)
            0x0011 => {
                let size = buffer.get(&mut system.memory, 1).min(0x10_0000);
                let descriptor = buffer.get(&mut system.memory, 2);
                let pointer = buffer.get(&mut system.memory, 3);
                let bytes = random_bytes(system.cpu.cycles, size as usize);
                system.memory.write_bytes(pointer, &bytes);
                buffer.set(&mut system.memory, 0, Header::new(command, 1, 2).0);
                buffer.set(&mut system.memory, 1, 0);
                buffer.set(&mut system.memory, 2, descriptor);
                buffer.set(&mut system.memory, 3, pointer);
                true
            }
            _ => false,
        },

        // network daemons
        "ndm:u" => match command {
            // EnterExclusiveState / LeaveExclusiveState / SuspendDaemons / ResumeDaemons /
            // OverrideDefaultDaemons / ClearHalfAwakeMacFilter, all no ops offline
            0x0001 | 0x0002 | 0x0006 | 0x0007 | 0x0008 | 0x0009 | 0x000A | 0x000E | 0x0012 | 0x0013 | 0x0014 => {
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            // QueryExclusiveMode / GetCurrentState / GetTargetState
            0x0003 | 0x0004 | 0x0005 => {
                buffer.reply(&mut system.memory, command, &[0]);
                true
            }
            _ => false,
        },

        // installed titles
        // the DLC and the update given w/ the title are installed, a title asking about others hears they aren't there
        "am:app" => match command {
            // GetDLCContentInfoCount(media type, title id), every content the DLC's TMD lists
            0x1001 => {
                let title_id = read_u64(system, buffer, 2);
                match system.dlc.iter().find(|dlc| dlc.title_id == title_id) {
                    Some(dlc) => {
                        let count = dlc.contents.len() as u32;
                        buffer.reply(&mut system.memory, command, &[count]);
                    }
                    None => buffer.reply_error(&mut system.memory, command, TITLE_NOT_FOUND),
                }
                true
            }
            // FindDLCContentInfos(media type, title id, count, the indices, where their infos go)
            0x1002 => {
                let title_id = read_u64(system, buffer, 2);
                let count = buffer.get(&mut system.memory, 4);
                let (indices, out) = (buffer.get(&mut system.memory, 6), buffer.get(&mut system.memory, 8));
                let Some(dlc) = system.dlc.iter().position(|dlc| dlc.title_id == title_id) else {
                    buffer.reply_error(&mut system.memory, command, TITLE_NOT_FOUND);
                    return true;
                };
                for i in 0..count {
                    use zakuro_cpu::Bus;
                    let index = system.memory.read16(indices + i * 2);
                    if let Some(content) = system.dlc[dlc].contents.iter().find(|content| content.index == index).copied() {
                        write_content_info(system, out + i * CONTENT_INFO_SIZE, &content);
                    }
                }
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            // ListDLCContentInfos(count, media type, title id, first, where the infos go), how many it wrote
            0x1003 => {
                let count = buffer.get(&mut system.memory, 1) as usize;
                let title_id = read_u64(system, buffer, 3);
                let first = buffer.get(&mut system.memory, 5) as usize;
                let out = buffer.get(&mut system.memory, 7);
                let Some(dlc) = system.dlc.iter().find(|dlc| dlc.title_id == title_id) else {
                    buffer.reply_error(&mut system.memory, command, TITLE_NOT_FOUND);
                    return true;
                };
                let contents: Vec<zakuro_fs::Content> = dlc.contents.iter().skip(first).take(count).copied().collect();
                for (i, content) in contents.iter().enumerate() {
                    write_content_info(system, out + i as u32 * CONTENT_INFO_SIZE, content);
                }
                buffer.reply(&mut system.memory, command, &[contents.len() as u32]);
                true
            }
            // GetDLCTitleInfos and GetPatchTitleInfos(media type, count, the title ids, where their infos go)
            0x1005 | 0x100D => {
                let count = buffer.get(&mut system.memory, 2);
                let (ids, out) = (buffer.get(&mut system.memory, 4), buffer.get(&mut system.memory, 6));
                let mut missing = false;
                for i in 0..count {
                    use zakuro_cpu::Bus;
                    let title_id = system.memory.read32(ids + i * 8) as u64 | (system.memory.read32(ids + i * 8 + 4) as u64) << 32;
                    let dlc = system.dlc.iter().find(|dlc| dlc.title_id == title_id).map(|dlc| dlc.version);
                    let update = system.title.as_ref().and_then(|title| title.update()).filter(|update| update.title_id == title_id);
                    let version = if command == 0x1005 { dlc } else { update.map(|update| update.version) };
                    let Some(version) = version else {
                        missing = true;
                        continue;
                    };
                    // the id, a size of 0, the version, and the type Citra gives
                    let at = out + i * 0x18;
                    for (offset, word) in [(0, title_id as u32), (4, (title_id >> 32) as u32), (8, 0), (12, 0), (16, version as u32), (20, 0x40)] {
                        system.memory.write32(at + offset, word);
                    }
                }
                if missing {
                    buffer.reply_error(&mut system.memory, command, TITLE_NOT_FOUND);
                } else {
                    buffer.reply(&mut system.memory, command, &[]);
                }
                true
            }
            // ListDataTitleTicketInfos(count, title id, first, where they go), a ticket for each DLC given
            0x1007 => {
                let count = buffer.get(&mut system.memory, 1);
                let title_id = read_u64(system, buffer, 2);
                let first = buffer.get(&mut system.memory, 4);
                let out = buffer.get(&mut system.memory, 6);
                let version = system.dlc.iter().find(|dlc| dlc.title_id == title_id).map(|dlc| dlc.version);
                match version.filter(|_| first == 0 && count > 0) {
                    Some(version) => {
                        use zakuro_cpu::Bus;
                        for (offset, word) in [(0, title_id as u32), (4, (title_id >> 32) as u32), (8, 0), (12, 0), (16, version as u32), (20, 0)] {
                            system.memory.write32(out + offset, word);
                        }
                        buffer.reply(&mut system.memory, command, &[1]);
                    }
                    None => buffer.reply(&mut system.memory, command, &[0]),
                }
                true
            }
            // GetNumDataTitleTickets and IsDataTitleInUse
            0x1006 | 0x1009 => {
                buffer.reply_error(&mut system.memory, command, TITLE_NOT_FOUND);
                true
            }
            _ => false,
        },

        // wifi connection
        "ac:u" | "ac:i" => match command {
            // CreateDefaultConfig, fills a 0x200 acuConfig struct in TLS static buffer 0 offline
            0x0001 => {
                reply_static_config(system, buffer, command, &[0u8; 0x200]);
                true
            }
            // ConnectAsync(pid, event, config), signals completion immediately so GetConnectResult reports offline
            // CancelConnectAsync / CloseAsync(pid, event) also signal their completion event
            0x0004 | 0x0007 | 0x0008 => {
                let event_handle = buffer.get(&mut system.memory, 4);
                if let Some(object) = system.kernel.resolve(event_handle) {
                    system.kernel.signal_event(object);
                }
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            // GetConnectResult(pid), succeeds when DECODE_ONLINE is enabled, else offline failure
            0x0005 => {
                if crate::services::soc::online_enabled() {
                    buffer.reply(&mut system.memory, command, &[]);
                } else {
                    buffer.reply_error(&mut system.memory, command, errors::NOT_CONNECTED.0);
                }
                true
            }
            // GetCloseResult(pid)
            0x0009 => {
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            // GetWifiStatus (2 = Internet when DECODE_ONLINE=1, 0 = offline)
            0x000D => {
                let status = if crate::services::soc::online_enabled() { 2 } else { 0 };
                buffer.reply(&mut system.memory, command, &[status]);
                true
            }
            // GetLastErrorCode / GetStatus / GetInfraPriority
            0x000A | 0x000E | 0x0027 => {
                buffer.reply(&mut system.memory, command, &[0]);
                true
            }
            // acuConfig mutators (SetFromApplication, SetAllowApType, SetRequestEulaVersion, etc.)
            0x0021..=0x0026 | 0x0028..=0x002F => {
                let last_word = header.normal_params() + header.translate_params();
                let in_ptr = buffer.get(&mut system.memory, last_word);
                let mut cfg_bytes = [0u8; 0x200];
                if in_ptr != 0 {
                    system.memory.read_bytes(in_ptr, &mut cfg_bytes);
                }
                reply_static_config(system, buffer, command, &cfg_bytes);
                true
            }
            // RegisterDisconnectEvent and SetClientVersion
            0x0030 | 0x0040 => {
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            // IsConnected
            0x003E => {
                let connected = if crate::services::soc::online_enabled() { 1 } else { 0 };
                buffer.reply(&mut system.memory, command, &[connected]);
                true
            }
            _ => false,
        },

        // BSD socket service: local session init/cleanup succeeds offline, socket ops fail via NOT_CONNECTED
        "soc:U" => match command {
            // InitializeSockets / ShutdownSockets
            0x0001 | 0x0019 => {
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            // Close / Gethostid (0.0.0.0 offline)
            0x000B | 0x0016 => {
                buffer.reply(&mut system.memory, command, &[0]);
                true
            }
            _ => false,
        },

        // accounts, background downloads and http
        // setting a session up works offline, only its requests need the network
        "act:u" | "act:a" | "boss:U" | "boss:P" | "http:C" => match command {
            0x0001 | 0x0039 => {
                buffer.reply(&mut system.memory, command, &[]);
                true
            }
            _ => false,
        },

        // Home Menu notification applet service, local to the console
        "news:u" | "news:s" => match command {
            // AddNotification
            0x0001 => {
                reply_with_buffers(system, buffer, header);
                true
            }
            // GetTotalNotifications
            0x0005 => {
                buffer.reply(&mut system.memory, command, &[0]);
                true
            }
            _ => false,
        },

        // Download Play fake client scanner, matches wireless room state like dlp:SRVR
        "dlp:FKCL" => {
            let room_open = system.room.as_ref().is_some_and(|room| room.open());
            match command {
                0x0001 | 0x000B if room_open => {
                    buffer.reply(&mut system.memory, command, &[]);
                    true
                }
                0x0002 => {
                    buffer.reply(&mut system.memory, command, &[]);
                    true
                }
                0x0003 | 0x0004 | 0x0008 | 0x0009 if room_open => {
                    buffer.reply(&mut system.memory, command, &[]);
                    true
                }
                0x0006 => {
                    buffer.reply(&mut system.memory, command, &[room_open as u32]);
                    true
                }
                0x0007 if room_open => {
                    buffer.reply(&mut system.memory, command, &[0]);
                    true
                }
                _ => false,
            }
        }

        // Retail consoles have no CTR debugger HostIO or ARM9 dev PXI unit attached
        "pxi:dev" | "$hioFIO" | "$hostio0" | "$hostio1" => {
            buffer.reply_error(&mut system.memory, command, errors::NOT_FOUND.0);
            true
        }

        _ => false,
    }
}

/// bytes nobody can tell from random, same for the same moment of a run so runs repeat, SplitMix64 from the console's clock
fn random_bytes(seed: u64, len: usize) -> Vec<u8> {
    let mut state = seed;
    let mut next = || {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    let mut bytes: Vec<u8> = Vec::with_capacity(len + 8);
    while bytes.len() < len {
        bytes.extend_from_slice(&next().to_le_bytes());
    }
    bytes.truncate(len);
    bytes
}

/// the size of AM's description of a title's content
const CONTENT_INFO_SIZE: u32 = 0x18;

/// a u64 the command passes as two words from index
fn read_u64(system: &mut System, buffer: &CommandBuffer, index: u32) -> u64 {
    buffer.get(&mut system.memory, index) as u64 | (buffer.get(&mut system.memory, index + 1) as u64) << 32
}

/// writes AM's description of a content at at (its index, type, id and size), and that it's owned and there when the file holds it
fn write_content_info(system: &mut System, at: u32, content: &zakuro_fs::Content) {
    use zakuro_cpu::Bus;
    const OWNED: u32 = 0x02;
    const DOWNLOADED: u32 = 0x01;
    let ownership = OWNED | if content.offset.is_some() { DOWNLOADED } else { 0 };
    for (offset, word) in [
        (0, content.index as u32 | (content.flags as u32) << 16),
        (4, content.id),
        (8, content.size as u32),
        (12, (content.size >> 32) as u32),
        (16, ownership),
        (20, 0),
    ] {
        system.memory.write32(at + offset, word);
    }
}

fn reply_static_config(system: &mut System, buffer: &CommandBuffer, command: u16, bytes: &[u8]) {
    let tls = system.kernel.current().map_or(0, |thread| thread.tls);
    let (destination, capacity) = buffer.static_buffer(&mut system.memory, tls, 0);
    let length = bytes.len().min(capacity as usize);
    if destination != 0 && length > 0 {
        system.memory.write_bytes(destination, &bytes[..length]);
    }
    buffer.set(&mut system.memory, 0, Header::new(command, 1, 2).0);
    buffer.set(&mut system.memory, 1, 0);
    buffer.set(&mut system.memory, 2, Descriptor::static_buffer(length as u32, 0));
    buffer.set(&mut system.memory, 3, destination);
}

fn reply_with_buffers(system: &mut System, buffer: &CommandBuffer, header: Header) {
    let first = 1 + header.normal_params();
    let translate: Vec<u32> = (0..header.translate_params())
        .map(|i| buffer.get(&mut system.memory, first + i))
        .collect();
    buffer.set(&mut system.memory, 0, Header::new(header.command_id(), 1, translate.len() as u32).0);
    buffer.set(&mut system.memory, 1, 0);
    for (i, &word) in translate.iter().enumerate() {
        buffer.set(&mut system.memory, 2 + i as u32, word);
    }
}
