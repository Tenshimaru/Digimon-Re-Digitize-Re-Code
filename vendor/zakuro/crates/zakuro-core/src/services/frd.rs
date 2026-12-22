//! frd:u, the friend list and this console's own friend details
//! the console keeps them itself and answers offline too, as one that never logged in and has no friends (relatable)
//! whatever needs the servers gets the offline reply

use zakuro_common::result::errors;

use crate::kernel::ipc::{CommandBuffer, Header};
use crate::services::cfg::REGION_USA;
use crate::System;

/// the platform a profile names, the 3DS
const PLATFORM_CTR: u32 = 2;

pub fn handle(system: &mut System, buffer: &CommandBuffer, header: Header) -> bool {
    let command = header.command_id();
    let (region, language) = (system.config.region, system.config.language);
    let online = crate::services::soc::online_enabled();
    let principal_id = if online {
        ((system.config.console_id as u32) & 0x7FFF_FFFF) | 0x1000_0000
    } else {
        0
    };
    match command {
        // HasLoggedIn and IsOnline
        0x0001 | 0x0002 => buffer.reply(&mut system.memory, command, &[online as u32]),
        // Login(event_handle) -> signals event when online
        0x0003 if online => {
            let ev = buffer.get(&mut system.memory, 2);
            if let Some(object) = system.kernel.resolve(ev) {
                system.kernel.signal_event(object);
            }
            buffer.reply(&mut system.memory, command, &[]);
        }
        // Logout, UpdateGameModeDescription, AttachToEventNotification,
        // SetNotificationMask and SetClientSdkVersion
        0x0004 | 0x0010 | 0x0020 | 0x0021 | 0x0027 | 0x0032 => buffer.reply(&mut system.memory, command, &[]),
        // GetMyFriendKey: principal_id, padding, local_friend_code (u64)
        0x0005 => {
            if online {
                let fc_lo = principal_id ^ 0x5245_4344;
                buffer.reply(&mut system.memory, command, &[principal_id, 0, fc_lo, 0x0001]);
            } else {
                buffer.reply(&mut system.memory, command, &[0; 4]);
            }
        }
        // GetMyPreference
        0x0006 => buffer.reply(&mut system.memory, command, &[online as u32, online as u32, 0]),
        // GetMyProfile, region, country, area and language, then platform
        0x0007 => {
            let country: u32 = if region == REGION_USA { 49 } else { 110 };
            let first = region as u32 | country << 8 | (language as u32) << 24;
            buffer.reply(&mut system.memory, command, &[first, PLATFORM_CTR]);
        }
        // GetMyPresence, into a static buffer that stays as it is
        0x0008 => buffer.reply(&mut system.memory, command, &[]),
        // GetMyScreenName, the user's name in eleven UTF-16 units
        0x0009 => {
            let screen_name = std::env::var("DECODE_TAMER_NAME")
                .ok()
                .filter(|s| !s.trim().is_empty() && online)
                .unwrap_or_else(|| {
                    if online && !system.config.username.trim().is_empty() {
                        system.config.username.clone()
                    } else {
                        "Player".to_owned()
                    }
                });
            let mut name = [0u8; 24];
            for (i, unit) in screen_name.encode_utf16().take(11).enumerate() {
                name[i * 2..i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
            }
            let words: Vec<u32> = name.as_chunks::<4>().0.iter().map(|&w| u32::from_le_bytes(w)).collect();
            buffer.reply(&mut system.memory, command, &words);
        }
        // GetMyMii
        0x000A => buffer.reply(&mut system.memory, command, &[0; 24]),
        // GetMyLocalAccountId
        0x000B => buffer.reply(&mut system.memory, command, &[1]),
        // GetMyPlayingGame and GetMyFavoriteGame
        0x000C | 0x000D => buffer.reply(&mut system.memory, command, &[0; 4]),
        // GetMyNcPrincipalId
        0x000E => buffer.reply(&mut system.memory, command, &[principal_id]),
        // GetMyComment
        0x000F => buffer.reply(&mut system.memory, command, &[0; 9]),
        // GetFriendKeyList and GetEventNotification
        0x0011 | 0x0022 => buffer.reply(&mut system.memory, command, &[0]),
        // lookups on friends the title names
        0x0012..=0x001A => buffer.reply(&mut system.memory, command, &[]),
        // IsIncludedInFriendList
        0x001B => buffer.reply(&mut system.memory, command, &[0]),
        // GetLastResponseResult
        0x0023 => {
            let res = if online { 0 } else { errors::NOT_CONNECTED.0 };
            buffer.reply(&mut system.memory, command, &[res]);
        }
        // GetMyPassword (0x004E), GetServiceLocator (0x004B), GetAuthToken (0x0066) when online
        0x004B | 0x004E | 0x0066 if online => {
            buffer.reply(&mut system.memory, command, &[0]);
        }
        _ => return false,
    }
    true
}
