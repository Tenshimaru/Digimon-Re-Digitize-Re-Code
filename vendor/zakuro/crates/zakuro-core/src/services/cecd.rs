//! cecd:u / cecd:s StreetPass (DigiStorage) service with persistent host storage
//! and non-blocking Cloud StreetPass exchange via https://api.digimonrevival.com.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::kernel::ipc::{CommandBuffer, Descriptor, Header};
use crate::kernel::object::{KObject, ObjectId};
use crate::kernel::sync::ResetType;
use crate::winhttp_net::{base64_decode, base64_encode, extract_json_string_array, http_post_json, json_escape};
use crate::System;

const WORKING: u32 = 0;
const IDLE: u32 = 1;
const DECODE_CEC_TITLE_ID: u32 = 0x000A_FC00;

#[derive(Default)]
struct CloudInboxQueue {
    messages: Mutex<VecDeque<Vec<u8>>>,
    sync_in_flight: std::sync::atomic::AtomicBool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CecdState {
    state: u32,
    events: Option<[ObjectId; 2]>,
    active_title_id: u32,
    active_data_type: u32,
    active_file_buffer: Vec<u8>,
    read_cursor: usize,
    #[serde(skip, default = "default_cloud_queue")]
    cloud: Arc<CloudInboxQueue>,
    #[serde(skip)]
    boot_synced: bool,
}

fn default_cloud_queue() -> Arc<CloudInboxQueue> {
    Arc::new(CloudInboxQueue::default())
}

impl Default for CecdState {
    fn default() -> Self {
        CecdState {
            state: IDLE,
            events: None,
            active_title_id: DECODE_CEC_TITLE_ID,
            active_data_type: 0,
            active_file_buffer: Vec::new(),
            read_cursor: 0,
            cloud: default_cloud_queue(),
            boot_synced: false,
        }
    }
}

fn streetpass_enabled() -> bool {
    if std::env::var("DECODE_VANILLA").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
        return false;
    }
    for key in ["DECODE_STREETPASS", "DECODE_STREETPASS_SYNC"] {
        if let Ok(v) = std::env::var(key) {
            let t = v.trim();
            if !t.is_empty() {
                return !(t == "0" || t.eq_ignore_ascii_case("false") || t.eq_ignore_ascii_case("off"));
            }
        }
    }
    true
}

fn server_url() -> Option<String> {
    if !streetpass_enabled() {
        return None;
    }
    if std::env::var("DECODE_ONLINE").is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("false"))
        || std::env::var("DECODE_COLOSSEUM_ONLINE").is_ok_and(|v| v == "0" || v.eq_ignore_ascii_case("false"))
    {
        return None;
    }
    let url = std::env::var("DECODE_COLOSSEUM_SERVER")
        .or_else(|_| std::env::var("DECODE_COLOSSEUM_SERVER_URL"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "https://api.digimonrevival.com".to_owned());
    Some(url.trim_end_matches('/').to_owned())
}

fn cecd_dir(data_dir: Option<&Path>, title_id: u32) -> Option<PathBuf> {
    let base = data_dir?;
    Some(base.join("user").join("cecd").join(format!("{title_id:08X}")))
}

fn persist_box_file(data_dir: Option<&Path>, title_id: u32, name: &str, bytes: &[u8]) {
    let Some(dir) = cecd_dir(data_dir, title_id) else { return };
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join(name), bytes);
    }
}

fn read_box_file(data_dir: Option<&Path>, title_id: u32, name: &str) -> Option<Vec<u8>> {
    let dir = cecd_dir(data_dir, title_id)?;
    std::fs::read(dir.join(name)).ok()
}

fn spawn_cloud_streetpass_sync(
    cloud: Arc<CloudInboxQueue>,
    data_dir: Option<PathBuf>,
    console_id: u64,
    username: String,
    outbox_msg: Option<Vec<u8>>,
) {
    let Some(api_base) = server_url() else { return };
    if cloud
        .sync_in_flight
        .compare_exchange(false, true, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst)
        .is_err()
    {
        return;
    }
    let _ = std::thread::Builder::new().name("cecd-cloud-sync".into()).spawn(move || {
        let device_id = format!("recode-{console_id:016x}");
        let tamer_name = std::env::var("DECODE_TAMER_NAME")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(username);
        let outbox_json = match &outbox_msg {
            Some(bytes) if !bytes.is_empty() => format!("[\"{}\"]", base64_encode(bytes)),
            _ => "[]".to_owned(),
        };
        let payload = format!(
            "{{\"device_id\":\"{}\",\"title_id\":\"00040000000AFC00\",\"tamer_name\":\"{}\",\"partner_species\":\"Partner\",\"outbox_messages_b64\":{}}}",
            json_escape(&device_id),
            json_escape(&tamer_name),
            outbox_json
        );
        let endpoint = format!("{api_base}/v1/streetpass/sync");
        if let Ok(resp_bytes) = http_post_json(&endpoint, &payload) {
            if let Ok(resp_text) = String::from_utf8(resp_bytes) {
                let b64_list = extract_json_string_array(&resp_text, "inbox_messages_b64");
                if let Ok(mut q) = cloud.messages.lock() {
                    for (idx, item) in b64_list.iter().enumerate() {
                        if let Ok(decoded) = base64_decode(item) {
                            if !decoded.is_empty() {
                                persist_box_file(
                                    data_dir.as_deref(),
                                    DECODE_CEC_TITLE_ID,
                                    &format!("inbox_{idx:02}.bin"),
                                    &decoded,
                                );
                                if q.len() < 32 {
                                    q.push_back(decoded);
                                }
                            }
                        }
                    }
                }
            }
        }
        cloud.sync_in_flight.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

fn ensure_boot_sync(system: &mut System) {
    if !system.services.cecd.boot_synced {
        system.services.cecd.boot_synced = true;
        // Load any cached inbox files from disk first so offline runs also retain synced partners
        if let Some(dir) = cecd_dir(system.config.data_dir.as_deref(), DECODE_CEC_TITLE_ID) {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                let mut files: Vec<PathBuf> = entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("inbox_") && n.ends_with(".bin"))
                    })
                    .collect();
                files.sort();
                if let Ok(mut q) = system.services.cecd.cloud.messages.lock() {
                    for f in files {
                        if let Ok(bytes) = std::fs::read(&f) {
                            if !bytes.is_empty() {
                                q.push_back(bytes);
                            }
                        }
                    }
                }
            }
        }
        spawn_cloud_streetpass_sync(
            system.services.cecd.cloud.clone(),
            system.config.data_dir.clone(),
            system.config.console_id,
            system.config.username.clone(),
            read_box_file(system.config.data_dir.as_deref(), DECODE_CEC_TITLE_ID, "outbox_latest.bin"),
        );
    }
}

pub fn handle(system: &mut System, buffer: &CommandBuffer, header: Header) -> bool {
    let command = header.command_id();
    let reply = |system: &mut System, values: &[u32]| buffer.reply(&mut system.memory, command, values);
    match command {
        // Open(program_id, file_type, open_flag) -> [result, file_size]
        0x0001 => {
            ensure_boot_sync(system);
            let title_id = buffer.get(&mut system.memory, 1);
            let data_type = buffer.get(&mut system.memory, 2);
            let eff_title = if title_id == 0 { DECODE_CEC_TITLE_ID } else { title_id };
            system.services.cecd.active_title_id = eff_title;
            system.services.cecd.active_data_type = data_type;
            system.services.cecd.read_cursor = 0;
            let fname = format!("type_{data_type}.bin");
            let loaded = read_box_file(system.config.data_dir.as_deref(), eff_title, &fname).unwrap_or_default();
            let size = loaded.len() as u32;
            system.services.cecd.active_file_buffer = loaded;
            reply(system, &[size]);
        }
        // Read(size, mapped_buffer) -> [result, bytes_read]
        0x0002 => {
            let max_size = buffer.get(&mut system.memory, 1) as usize;
            let desc = buffer.get(&mut system.memory, 2);
            let dst_ptr = buffer.get(&mut system.memory, 3);
            let cur = system.services.cecd.read_cursor;
            let avail = system.services.cecd.active_file_buffer.get(cur..).unwrap_or(&[]);
            let to_copy = avail.len().min(max_size);
            if dst_ptr != 0 && to_copy > 0 {
                let slice = avail[..to_copy].to_vec();
                system.memory.write_bytes(dst_ptr, &slice);
            }
            system.services.cecd.read_cursor += to_copy;
            buffer.set(&mut system.memory, 0, Header::new(command, 2, 2).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, to_copy as u32);
            buffer.set(&mut system.memory, 3, desc);
            buffer.set(&mut system.memory, 4, dst_ptr);
        }
        // ReadMessage / ReadMessageWithHmac
        0x0003 | 0x0004 => {
            ensure_boot_sync(system);
            let is_hmac = command == 0x0004;
            let buf_size = buffer.get(&mut system.memory, 4) as usize;
            let map_idx = if is_hmac { 9 } else { 7 };
            let desc = buffer.get(&mut system.memory, map_idx);
            let dst_ptr = buffer.get(&mut system.memory, map_idx + 1);
            let msg = system
                .services
                .cecd
                .cloud
                .messages
                .lock()
                .ok()
                .and_then(|mut q| q.pop_front())
                .unwrap_or_default();
            let n = msg.len().min(buf_size);
            if dst_ptr != 0 && n > 0 {
                system.memory.write_bytes(dst_ptr, &msg[..n]);
            }
            buffer.set(&mut system.memory, 0, Header::new(command, 2, 2).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, n as u32);
            buffer.set(&mut system.memory, 3, desc);
            buffer.set(&mut system.memory, 4, dst_ptr);
        }
        // Write(size, mapped_buffer)
        0x0005 => {
            let size = buffer.get(&mut system.memory, 1).min(0x20_000) as usize;
            let desc = buffer.get(&mut system.memory, 2);
            let src_ptr = buffer.get(&mut system.memory, 3);
            let mut data = vec![0u8; size];
            if src_ptr != 0 && size > 0 {
                system.memory.read_bytes(src_ptr, &mut data);
            }
            let eff_title = system.services.cecd.active_title_id;
            let dtype = system.services.cecd.active_data_type;
            persist_box_file(system.config.data_dir.as_deref(), eff_title, &format!("type_{dtype}.bin"), &data);
            system.services.cecd.active_file_buffer = data;
            buffer.set(&mut system.memory, 0, Header::new(command, 1, 2).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, desc);
            buffer.set(&mut system.memory, 3, src_ptr);
        }
        // WriteMessage / WriteMessageWithHmac
        0x0006 | 0x0007 => {
            let is_hmac = command == 0x0007;
            let title_id = buffer.get(&mut system.memory, 1);
            let msg_size = buffer.get(&mut system.memory, 3).min(0x20_000) as usize;
            let src_desc_idx = if is_hmac { 6 } else { 4 };
            let src_ptr = buffer.get(&mut system.memory, src_desc_idx + 1);
            let mut msg = vec![0u8; msg_size];
            if src_ptr != 0 && msg_size > 0 {
                system.memory.read_bytes(src_ptr, &mut msg);
            }
            let eff_title = if title_id == 0 { DECODE_CEC_TITLE_ID } else { title_id };
            persist_box_file(system.config.data_dir.as_deref(), eff_title, "outbox_latest.bin", &msg);
            spawn_cloud_streetpass_sync(
                system.services.cecd.cloud.clone(),
                system.config.data_dir.clone(),
                system.config.console_id,
                system.config.username.clone(),
                Some(msg),
            );
            reply_passthrough_buffers(system, buffer, header);
        }
        // Delete / SetData / ReadData / CreateCecInfoBuffer / Stop / Overwrite
        0x0008 | 0x0009 | 0x000A | 0x0013 | 0x0016 | 0x0017 | 0x001A => {
            reply_passthrough_buffers(system, buffer, header);
        }
        // Start and Stop
        0x000B | 0x000C => {
            ensure_boot_sync(system);
            system.services.cecd.state = if command == 0x000B { WORKING } else { IDLE };
            let evs = events(system);
            system.kernel.signal_event(evs[1]);
            if system.services.cecd.cloud.messages.lock().is_ok_and(|q| !q.is_empty()) {
                system.kernel.signal_event(evs[0]);
            }
            reply(system, &[]);
        }
        // GetCecInfoBuffer(size, type, out_buf) -> [result]
        0x000D => {
            ensure_boot_sync(system);
            let size = buffer.get(&mut system.memory, 1).min(0x4000) as usize;
            let desc = buffer.get(&mut system.memory, 3);
            let dst_ptr = buffer.get(&mut system.memory, 4);
            if dst_ptr != 0 && size > 0 {
                let zeros = vec![0u8; size];
                system.memory.write_bytes(dst_ptr, &zeros);
            }
            buffer.set(&mut system.memory, 0, Header::new(command, 1, 2).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, desc);
            buffer.set(&mut system.memory, 3, dst_ptr);
        }
        // GetCecdState
        0x000E => {
            let state = system.services.cecd.state;
            reply(system, &[state]);
        }
        // GetCecInfoEventHandle, GetChangeStateEventHandle
        0x000F | 0x0010 => {
            ensure_boot_sync(system);
            let object = events(system)[command as usize - 0x000F];
            let handle = system.kernel.handles.create(&mut system.kernel.objects, object, "cecd:u event");
            buffer.set(&mut system.memory, 0, Header::new(command, 1, 2).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, Descriptor::handles(1));
            buffer.set(&mut system.memory, 3, handle);
        }
        // OpenAndWrite(buffer_size, title_id, file_type, option, pid_desc, pid, map_desc, src_ptr)
        0x0011 => {
            let size = buffer.get(&mut system.memory, 1).min(0x20_000) as usize;
            let title_id = buffer.get(&mut system.memory, 2);
            let file_type = buffer.get(&mut system.memory, 3);
            let eff_title = if title_id == 0 { DECODE_CEC_TITLE_ID } else { title_id };
            let total_words = 1 + header.normal_params() + header.translate_params();
            let src_ptr = if total_words >= 2 { buffer.get(&mut system.memory, total_words - 1) } else { 0 };
            let mut data = vec![0u8; size];
            if src_ptr != 0 && size > 0 {
                system.memory.read_bytes(src_ptr, &mut data);
            }
            persist_box_file(
                system.config.data_dir.as_deref(),
                eff_title,
                &format!("openwrite_{file_type}.bin"),
                &data,
            );
            persist_box_file(system.config.data_dir.as_deref(), eff_title, "outbox_latest.bin", &data);
            spawn_cloud_streetpass_sync(
                system.services.cecd.cloud.clone(),
                system.config.data_dir.clone(),
                system.config.console_id,
                system.config.username.clone(),
                Some(data),
            );
            reply_passthrough_buffers(system, buffer, header);
        }
        // OpenAndRead(buffer_size, title_id, file_type, option, ...) -> [result, bytes_read]
        0x0012 => {
            // Preserve offline empty behavior when no data_dir/cloud messages exist
            let max_size = buffer.get(&mut system.memory, 1).min(0x20_000) as usize;
            let title_id = buffer.get(&mut system.memory, 2);
            let file_type = buffer.get(&mut system.memory, 3);
            if system.config.data_dir.is_some() {
                ensure_boot_sync(system);
            }
            let total_words = 1 + header.normal_params() + header.translate_params();
            let has_mapped_buf = header.translate_params() >= 2;
            let dst_ptr = if has_mapped_buf { buffer.get(&mut system.memory, total_words - 1) } else { 0 };
            let map_desc = if has_mapped_buf { buffer.get(&mut system.memory, total_words - 2) } else { 0 };

            let eff_title = if title_id == 0 { DECODE_CEC_TITLE_ID } else { title_id };
            let payload = system
                .services
                .cecd
                .cloud
                .messages
                .lock()
                .ok()
                .and_then(|mut q| q.pop_front())
                .or_else(|| read_box_file(system.config.data_dir.as_deref(), eff_title, &format!("openwrite_{file_type}.bin")))
                .unwrap_or_default();

            let n = if dst_ptr != 0 { payload.len().min(max_size) } else { 0 };
            if dst_ptr != 0 && n > 0 {
                system.memory.write_bytes(dst_ptr, &payload[..n]);
            }
            if has_mapped_buf {
                buffer.set(&mut system.memory, 0, Header::new(command, 2, 2).0);
                buffer.set(&mut system.memory, 1, 0);
                buffer.set(&mut system.memory, 2, n as u32);
                buffer.set(&mut system.memory, 3, map_desc);
                buffer.set(&mut system.memory, 4, dst_ptr);
            } else {
                reply(system, &[n as u32]);
            }
        }
        _ => return false,
    }
    true
}

fn reply_passthrough_buffers(system: &mut System, buffer: &CommandBuffer, header: Header) {
    let first = 1 + header.normal_params();
    let mut mapped = Vec::new();
    let mut i = 0;
    while i < header.translate_params() {
        let desc = buffer.get(&mut system.memory, first + i);
        // Static/mapped buffer descriptors have low nibble 0x2/0x4/0x6; process-id descriptors (0x00000020) are not echoed
        if (desc & 0xF) != 0 && i + 1 < header.translate_params() {
            let ptr = buffer.get(&mut system.memory, first + i + 1);
            mapped.push(desc);
            mapped.push(ptr);
            i += 2;
        } else {
            i += 2;
        }
    }
    buffer.set(&mut system.memory, 0, Header::new(header.command_id(), 1, mapped.len() as u32).0);
    buffer.set(&mut system.memory, 1, 0);
    for (idx, word) in mapped.into_iter().enumerate() {
        buffer.set(&mut system.memory, 2 + idx as u32, word);
    }
}

fn events(system: &mut System) -> [ObjectId; 2] {
    if let Some(events) = system.services.cecd.events {
        return events;
    }
    let events = ["cecd:u:InfoEvent", "cecd:u:ChangeStateEvent"].map(|name| {
        let object = system.kernel.objects.insert(KObject::Event(crate::kernel::sync::Event::new(ResetType::OneShot, name)));
        system.kernel.objects.add_ref(object);
        object
    });
    system.services.cecd.events = Some(events);
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::tests::system_with_thread;
    use crate::services::{handle_request, Target};

    #[test]
    fn the_inbox_reads_empty_offline() {
        let (mut system, buffer) = system_with_thread();
        buffer.set(&mut system.memory, 0, Header::new(0x0012, 4, 0).0);
        buffer.set(&mut system.memory, 1, 0x0000_0060);
        buffer.set(&mut system.memory, 2, 0x000E_C300);
        buffer.set(&mut system.memory, 3, 2);
        buffer.set(&mut system.memory, 4, 0x0000_1012);

        handle_request(&mut system, Target::service("cecd:u".into(), 0));

        assert_eq!(buffer.header(&mut system.memory), Header::new(0x0012, 2, 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        assert_eq!(buffer.get(&mut system.memory, 2), 0);
        assert!(system.services.unimplemented.is_empty());
    }

    #[test]
    fn open_write_and_read_roundtrip_on_host_storage() {
        let (mut system, buffer) = system_with_thread();
        let temp_dir = std::env::temp_dir().join(format!("recode-cecd-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::env::set_var("DECODE_ONLINE", "0");
        system.config.data_dir = Some(temp_dir.clone());

        let payload = b"RECODE_DIGISTORAGE_TAMER_CARD_V1";
        let guest_src = 0x0800_1000u32;
        let guest_dst = 0x0800_2000u32;
        let block = system
            .memory
            .phys
            .allocate(crate::memory::MemoryRegion::Base, 0x4000)
            .unwrap();
        system.memory.map(
            0x0800_0000,
            block.addr,
            0x4000,
            crate::memory::Permission::READ | crate::memory::Permission::WRITE,
            crate::memory::MemoryState::Private,
        );
        system.memory.write_bytes(guest_src, payload);

        // Open(0x000AFC00, 2, 6)
        buffer.set(&mut system.memory, 0, Header::new(0x0001, 3, 0).0);
        buffer.set(&mut system.memory, 1, DECODE_CEC_TITLE_ID);
        buffer.set(&mut system.memory, 2, 2);
        buffer.set(&mut system.memory, 3, 6);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        // Write(size, desc, src_ptr)
        buffer.set(&mut system.memory, 0, Header::new(0x0005, 1, 2).0);
        buffer.set(&mut system.memory, 1, payload.len() as u32);
        buffer.set(&mut system.memory, 2, ((payload.len() as u32) << 14) | 2);
        buffer.set(&mut system.memory, 3, guest_src);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);

        // Re-open & Read back
        buffer.set(&mut system.memory, 0, Header::new(0x0001, 3, 0).0);
        buffer.set(&mut system.memory, 1, DECODE_CEC_TITLE_ID);
        buffer.set(&mut system.memory, 2, 2);
        buffer.set(&mut system.memory, 3, 1);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 2), payload.len() as u32);

        buffer.set(&mut system.memory, 0, Header::new(0x0002, 1, 2).0);
        buffer.set(&mut system.memory, 1, 64);
        buffer.set(&mut system.memory, 2, (64 << 14) | 2);
        buffer.set(&mut system.memory, 3, guest_dst);
        handle_request(&mut system, Target::service("cecd:u".into(), 0));
        assert_eq!(buffer.get(&mut system.memory, 1), 0);
        assert_eq!(buffer.get(&mut system.memory, 2), payload.len() as u32);
        let mut out = vec![0u8; payload.len()];
        system.memory.read_bytes(guest_dst, &mut out);
        assert_eq!(out, payload);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
