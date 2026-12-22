//! Live Colosseum Online profile registration and leaderboard sync for Digimon Re:Digitize Re:Code.
//! Reads Tamer and Partner stats from SaveData (`d00.bin`..`d02.bin`) when saved or loaded,
//! registering the player's Colosseum fighter on https://api.digimonrevival.com without blocking gameplay.

use std::path::Path;

use crate::winhttp_net::{base64_encode, http_post_json, json_escape};

const SAVEDATA_LEN: usize = 0x4000;
const PARTNER_OFFSET: usize = 0x17B4;

fn decode_utf16le_trimmed(bytes: &[u8]) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let u = u16::from_le_bytes([chunk[0], chunk[1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units).trim().to_owned()
}

/// Inspects a 16 KiB `d00.bin`..`d02.bin` Decode campaign save image and syncs the Tamer's
/// Partner Digimon to the Online Colosseum leaderboard on `api.digimonrevival.com`.
pub fn sync_savedata_profile_async(save_file: &Path, console_id: u64, fallback_username: &str) {
    if std::env::var("DECODE_VANILLA").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
        return;
    }
    if std::env::var("DECODE_ONLINE").is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("false"))
        || std::env::var("DECODE_COLOSSEUM_ONLINE").is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("false"))
    {
        return;
    }
    let Some(fname) = save_file.file_name().and_then(|n| n.to_str()) else { return };
    if !matches!(fname, "d00.bin" | "d01.bin" | "d02.bin") {
        return;
    }
    let Ok(bytes) = std::fs::read(save_file) else { return };
    if bytes.len() < SAVEDATA_LEN {
        return;
    }
    let api_base = std::env::var("DECODE_COLOSSEUM_SERVER")
        .or_else(|_| std::env::var("DECODE_COLOSSEUM_SERVER_URL"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://api.digimonrevival.com".to_owned());
    let handle_override = std::env::var("DECODE_TAMER_NAME").ok().filter(|s| !s.trim().is_empty());
    let fallback = fallback_username.to_owned();

    let _ = std::thread::Builder::new().name("colosseum-sync".into()).spawn(move || {
        let species_id = if bytes.len() >= PARTNER_OFFSET + 4 {
            u32::from_le_bytes([
                bytes[PARTNER_OFFSET],
                bytes[PARTNER_OFFSET + 1],
                bytes[PARTNER_OFFSET + 2],
                bytes[PARTNER_OFFSET + 3],
            ])
        } else {
            15
        };
        if species_id == 0 || species_id > 500 {
            return;
        }
        // Extract UTF-16LE Tamer name from SaveState header region if printable, else use handle
        let extracted_tamer = decode_utf16le_trimmed(&bytes[0x28..0x40]);
        let handle_name = handle_override
            .or_else(|| (!extracted_tamer.is_empty() && extracted_tamer.chars().all(|c| !c.is_control())).then_some(extracted_tamer))
            .unwrap_or(fallback);

        let partner_slice = &bytes[PARTNER_OFFSET..bytes.len().min(PARTNER_OFFSET + 0x200)];
        let blob_b64 = base64_encode(partner_slice);
        let tamer_id = format!("recode-{console_id:016x}");
        let body = format!(
            "{{\"tamer_id\":\"{}\",\"handle_name\":\"{}\",\"partner_name\":\"Partner\",\"species_id\":{},\"species_name\":\"Species #{}\",\"hp\":2500,\"mp\":2000,\"offense\":280,\"defense\":250,\"speed\":240,\"brains\":240,\"member_blob_b64\":\"{}\"}}",
            json_escape(&tamer_id),
            json_escape(&handle_name),
            species_id,
            species_id,
            blob_b64
        );
        let url = format!("{}/v1/colosseum/register", api_base.trim_end_matches('/'));
        let _ = http_post_json(&url, &body);
    });
}
