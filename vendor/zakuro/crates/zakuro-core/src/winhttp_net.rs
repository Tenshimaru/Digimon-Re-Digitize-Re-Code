//! Native HTTPS and WebSocket client transport for Colosseum Online, StreetPass Cloud,
//! and Internet Wireless UDS rooms. Uses OS-native WinHTTP on Windows (zero extra crates,
//! full Let's Encrypt TLS validation) with plain TCP HTTP/WS support on all platforms.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ParsedUrl {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
}

impl ParsedUrl {
    pub fn parse(raw: &str, default_secure: bool) -> Result<Self, String> {
        let trimmed = raw.trim();
        let (secure, rest) = if let Some(r) = trimmed.strip_prefix("https://").or_else(|| trimmed.strip_prefix("wss://")) {
            (true, r)
        } else if let Some(r) = trimmed.strip_prefix("http://").or_else(|| trimmed.strip_prefix("ws://")) {
            (false, r)
        } else {
            (default_secure, trimmed)
        };
        let (authority, path_and_query) = match rest.find('/') {
            Some(idx) => (&rest[..idx], rest[idx..].to_owned()),
            None => (rest, "/".to_owned()),
        };
        if authority.is_empty() {
            return Err("empty URL host".into());
        }
        let default_port = if secure { 443 } else { 80 };
        let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
            if !h.contains(':') {
                let parsed_port = p.parse::<u16>().map_err(|_| format!("invalid port '{p}'"))?;
                (h.to_owned(), parsed_port)
            } else {
                (authority.to_owned(), default_port)
            }
        } else {
            (authority.to_owned(), default_port)
        };
        Ok(ParsedUrl { secure, host, port, path_and_query })
    }
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        if chunk.len() < 2 {
            return Err("truncated base64".into());
        }
        let v0 = val(chunk[0]).ok_or("invalid base64 char")? as u32;
        let v1 = val(chunk[1]).ok_or("invalid base64 char")? as u32;
        let v2 = if chunk.len() > 2 { val(chunk[2]).ok_or("invalid base64 char")? as u32 } else { 0 };
        let v3 = if chunk.len() > 3 { val(chunk[3]).ok_or("invalid base64 char")? as u32 } else { 0 };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xFF) as u8);
        if chunk.len() > 2 {
            out.push(((n >> 8) & 0xFF) as u8);
        }
        if chunk.len() > 3 {
            out.push((n & 0xFF) as u8);
        }
    }
    Ok(out)
}

pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Extracts string elements from `"inbox_messages_b64": ["...", "..."]` in a JSON response.
pub fn extract_json_string_array(json_text: &str, field_name: &str) -> Vec<String> {
    let needle = format!("\"{field_name}\"");
    let Some(start) = json_text.find(&needle) else { return Vec::new() };
    let rest = &json_text[start + needle.len()..];
    let Some(open_bracket) = rest.find('[') else { return Vec::new() };
    let mut chars = rest[open_bracket + 1..].chars();
    let mut items = Vec::new();
    while let Some(ch) = chars.next() {
        match ch {
            ']' => break,
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    if c == '"' {
                        break;
                    } else if c == '\\' {
                        if let Some(esc) = chars.next() {
                            s.push(esc);
                        }
                    } else {
                        s.push(c);
                    }
                }
                items.push(s);
            }
            _ => {}
        }
    }
    items
}

pub fn http_get(url: &str) -> Result<Vec<u8>, String> {
    let parsed = ParsedUrl::parse(url, true)?;
    #[cfg(windows)]
    if parsed.secure {
        return winhttp_imp::request(&parsed, "GET", None, None);
    }
    plain_http_request(&parsed, "GET", None, None)
}

pub fn http_post_json(url: &str, json_body: &str) -> Result<Vec<u8>, String> {
    let parsed = ParsedUrl::parse(url, true)?;
    #[cfg(windows)]
    if parsed.secure {
        return winhttp_imp::request(
            &parsed,
            "POST",
            Some("Content-Type: application/json; charset=utf-8\r\n"),
            Some(json_body.as_bytes()),
        );
    }
    plain_http_request(
        &parsed,
        "POST",
        Some("application/json; charset=utf-8"),
        Some(json_body.as_bytes()),
    )
}

fn plain_http_request(
    url: &ParsedUrl,
    method: &str,
    content_type: Option<&str>,
    body: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    if url.secure {
        return Err("HTTPS requires Windows WinHTTP in offline build".into());
    }
    let addr = format!("{}:{}", url.host, url.port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or_else(|| format!("cannot resolve {}", url.host))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(6)).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let payload = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n",
        url.path_and_query,
        url.host,
        payload.len()
    );
    if let Some(ct) = content_type {
        req.push_str(&format!("Content-Type: {ct}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    if !payload.is_empty() {
        stream.write_all(payload).map_err(|e| e.to_string())?;
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let Some(hdr_end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Err("malformed HTTP response".into());
    };
    let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]);
    let status_ok = hdr_str
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .is_some_and(|code| (200..300).contains(&code));
    if !status_ok {
        return Err(format!("HTTP error: {}", hdr_str.lines().next().unwrap_or("unknown")));
    }
    Ok(raw[hdr_end + 4..].to_vec())
}

// ---------------------------------------------------------------------------
// Full-Duplex Binary WebSocket Stream Adapter (`Read` + `Write`)
// ---------------------------------------------------------------------------

pub trait RoomIo {
    fn into_split(self) -> (Box<dyn Read + Send>, Box<dyn Write + Send>, Arc<dyn Fn() + Send + Sync>);
}

pub fn connect_websocket(url: &str) -> Result<(Box<dyn Read + Send>, Box<dyn Write + Send>, Arc<dyn Fn() + Send + Sync>), String> {
    let parsed = ParsedUrl::parse(url, true)?;
    #[cfg(windows)]
    if parsed.secure {
        return winhttp_imp::connect_wss(&parsed);
    }
    connect_plain_ws(&parsed)
}

fn connect_plain_ws(
    url: &ParsedUrl,
) -> Result<(Box<dyn Read + Send>, Box<dyn Write + Send>, Arc<dyn Fn() + Send + Sync>), String> {
    if url.secure {
        return Err("wss:// requires Windows WinHTTP".into());
    }
    let addr = format!("{}:{}", url.host, url.port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .next()
        .ok_or_else(|| format!("cannot resolve {}", url.host))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| e.to_string())?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let ws_key = base64_encode(b"ReCodeUdsKey2026");
    let handshake = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {ws_key}\r\nSec-WebSocket-Version: 13\r\n\r\n",
        url.path_and_query, url.host
    );
    stream.write_all(handshake.as_bytes()).map_err(|e| e.to_string())?;
    let mut hdr = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while hdr.len() < 8192 {
        let n = stream.read(&mut byte).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("WebSocket handshake closed early".into());
        }
        hdr.push(byte[0]);
        if hdr.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let hdr_str = String::from_utf8_lossy(&hdr);
    if !hdr_str.starts_with("HTTP/1.1 101") {
        return Err(format!("WebSocket upgrade rejected: {}", hdr_str.lines().next().unwrap_or("")));
    }
    let _ = stream.set_read_timeout(None);
    let writer_sock = stream.try_clone().map_err(|e| e.to_string())?;
    let close_sock = stream.try_clone().map_err(|e| e.to_string())?;
    let closer: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = close_sock.shutdown(std::net::Shutdown::Both);
    });
    Ok((
        Box::new(PlainWsReader { sock: stream, pending: Vec::new(), pos: 0 }),
        Box::new(PlainWsWriter { sock: writer_sock, mask_seed: 0x5245_4344 }),
        closer,
    ))
}

struct PlainWsReader {
    sock: TcpStream,
    pending: Vec<u8>,
    pos: usize,
}

impl Read for PlainWsReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.pending.len() {
            let mut h2 = [0u8; 2];
            self.sock.read_exact(&mut h2)?;
            let opcode = h2[0] & 0x0F;
            let masked = (h2[1] & 0x80) != 0;
            let mut len = (h2[1] & 0x7F) as usize;
            if len == 126 {
                let mut ext = [0u8; 2];
                self.sock.read_exact(&mut ext)?;
                len = u16::from_be_bytes(ext) as usize;
            } else if len == 127 {
                let mut ext = [0u8; 8];
                self.sock.read_exact(&mut ext)?;
                len = u64::from_be_bytes(ext) as usize;
            }
            if len > 256 * 1024 {
                return Err(std::io::Error::other("ws frame too large"));
            }
            let mut mask = [0u8; 4];
            if masked {
                self.sock.read_exact(&mut mask)?;
            }
            let mut data = vec![0u8; len];
            self.sock.read_exact(&mut data)?;
            if masked {
                for (i, b) in data.iter_mut().enumerate() {
                    *b ^= mask[i & 3];
                }
            }
            if opcode == 0x08 {
                return Ok(0);
            }
            if opcode == 0x01 || opcode == 0x02 || opcode == 0x00 {
                self.pending = data;
                self.pos = 0;
            }
        }
        let avail = self.pending.len() - self.pos;
        let n = avail.min(out.len());
        out[..n].copy_from_slice(&self.pending[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

struct PlainWsWriter {
    sock: TcpStream,
    mask_seed: u32,
}

impl Write for PlainWsWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.mask_seed = self.mask_seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let mask = self.mask_seed.to_le_bytes();
        let mut frame = Vec::with_capacity(14 + buf.len());
        frame.push(0x82); // FIN + Binary
        if buf.len() < 126 {
            frame.push(0x80 | (buf.len() as u8));
        } else if buf.len() < 65536 {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(buf.len() as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(buf.len() as u64).to_be_bytes());
        }
        frame.extend_from_slice(&mask);
        for (i, &b) in buf.iter().enumerate() {
            frame.push(b ^ mask[i & 3]);
        }
        self.sock.write_all(&frame)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.sock.flush()
    }
}

#[cfg(windows)]
mod winhttp_imp {
    use super::*;
    use core::ffi::c_void;

    type HInternet = *mut c_void;

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET: u32 = 114;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
    const WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE: u32 = 0;
    const WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE: u32 = 4;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access_type: u32,
            proxy: *const u16,
            proxy_bypass: *const u16,
            flags: u32,
        ) -> HInternet;
        fn WinHttpConnect(
            session: HInternet,
            server_name: *const u16,
            server_port: u16,
            reserved: u32,
        ) -> HInternet;
        fn WinHttpOpenRequest(
            connect: HInternet,
            verb: *const u16,
            object_name: *const u16,
            version: *const u16,
            referrer: *const u16,
            accept_types: *const *const u16,
            flags: u32,
        ) -> HInternet;
        fn WinHttpSetTimeouts(
            internet: HInternet,
            resolve_ms: i32,
            connect_ms: i32,
            send_ms: i32,
            receive_ms: i32,
        ) -> i32;
        fn WinHttpSetOption(
            internet: HInternet,
            option: u32,
            buffer: *const c_void,
            buffer_len: u32,
        ) -> i32;
        fn WinHttpSendRequest(
            request: HInternet,
            headers: *const u16,
            headers_len: u32,
            optional: *const c_void,
            optional_len: u32,
            total_len: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(request: HInternet, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            request: HInternet,
            info_level: u32,
            name: *const u16,
            buffer: *mut c_void,
            buffer_len: *mut u32,
            index: *mut u32,
        ) -> i32;
        fn WinHttpReadData(
            request: HInternet,
            buffer: *mut c_void,
            bytes_to_read: u32,
            bytes_read: *mut u32,
        ) -> i32;
        fn WinHttpWebSocketCompleteUpgrade(request: HInternet, context: usize) -> HInternet;
        fn WinHttpWebSocketSend(
            websocket: HInternet,
            buffer_type: u32,
            buffer: *const c_void,
            buffer_len: u32,
        ) -> u32;
        fn WinHttpWebSocketReceive(
            websocket: HInternet,
            buffer: *mut c_void,
            buffer_len: u32,
            bytes_read: *mut u32,
            buffer_type: *mut u32,
        ) -> u32;
        fn WinHttpWebSocketClose(
            websocket: HInternet,
            status: u16,
            reason: *const c_void,
            reason_len: u32,
        ) -> u32;
        fn WinHttpCloseHandle(internet: HInternet) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct HandleGuard(HInternet);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    let _ = WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    pub fn request(
        url: &ParsedUrl,
        method: &str,
        extra_headers: Option<&str>,
        body: Option<&[u8]>,
    ) -> Result<Vec<u8>, String> {
        unsafe {
            let agent = wide("DigimonReDigitizeReCode/1.0");
            let session = HandleGuard(WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            ));
            if session.0.is_null() {
                return Err("WinHttpOpen failed".into());
            }
            let _ = WinHttpSetTimeouts(session.0, 5000, 6000, 10000, 15000);
            let host_w = wide(&url.host);
            let conn = HandleGuard(WinHttpConnect(session.0, host_w.as_ptr(), url.port, 0));
            if conn.0.is_null() {
                return Err(format!("WinHttpConnect failed for {}:{}", url.host, url.port));
            }
            let verb_w = wide(method);
            let path_w = wide(&url.path_and_query);
            let flags = if url.secure { WINHTTP_FLAG_SECURE } else { 0 };
            let req = HandleGuard(WinHttpOpenRequest(
                conn.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
            ));
            if req.0.is_null() {
                return Err("WinHttpOpenRequest failed".into());
            }
            let hdr_w = extra_headers.map(wide);
            let (hdr_ptr, hdr_len) = match &hdr_w {
                Some(w) => (w.as_ptr(), (w.len().saturating_sub(1)) as u32),
                None => (std::ptr::null(), 0),
            };
            let payload = body.unwrap_or(&[]);
            let ok = WinHttpSendRequest(
                req.0,
                hdr_ptr,
                hdr_len,
                if payload.is_empty() { std::ptr::null() } else { payload.as_ptr() as *const c_void },
                payload.len() as u32,
                payload.len() as u32,
                0,
            );
            if ok == 0 {
                return Err(format!("WinHttpSendRequest failed for {}", url.host));
            }
            if WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0 {
                return Err("WinHttpReceiveResponse failed".into());
            }
            let mut status_code: u32 = 0;
            let mut status_sz = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                std::ptr::null(),
                (&mut status_code as *mut u32) as *mut c_void,
                &mut status_sz,
                std::ptr::null_mut(),
            );
            if !(200..300).contains(&status_code) {
                return Err(format!("HTTP status {status_code} from {}", url.host));
            }
            let mut out = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let mut n_read: u32 = 0;
                if WinHttpReadData(req.0, chunk.as_mut_ptr() as *mut c_void, chunk.len() as u32, &mut n_read) == 0 {
                    return Err("WinHttpReadData failed".into());
                }
                if n_read == 0 {
                    break;
                }
                out.extend_from_slice(&chunk[..n_read as usize]);
            }
            Ok(out)
        }
    }

    struct SharedWs {
        session: HInternet,
        conn: HInternet,
        ws: HInternet,
        closed: AtomicBool,
        send_lock: Mutex<()>,
    }

    unsafe impl Send for SharedWs {}
    unsafe impl Sync for SharedWs {}

    impl SharedWs {
        fn shutdown(&self) {
            if !self.closed.swap(true, Ordering::SeqCst) {
                unsafe {
                    let _ = WinHttpWebSocketClose(self.ws, 1000, std::ptr::null(), 0);
                }
            }
        }
    }

    impl Drop for SharedWs {
        fn drop(&mut self) {
            unsafe {
                if !self.ws.is_null() {
                    let _ = WinHttpCloseHandle(self.ws);
                }
                if !self.conn.is_null() {
                    let _ = WinHttpCloseHandle(self.conn);
                }
                if !self.session.is_null() {
                    let _ = WinHttpCloseHandle(self.session);
                }
            }
        }
    }

    struct WinWsReader {
        shared: Arc<SharedWs>,
        buf: Vec<u8>,
        pos: usize,
    }

    impl Read for WinWsReader {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            while self.pos >= self.buf.len() {
                if self.shared.closed.load(Ordering::Relaxed) {
                    return Ok(0);
                }
                let mut temp = vec![0u8; 65536];
                let mut bytes_read: u32 = 0;
                let mut buf_type: u32 = 0;
                let err = unsafe {
                    WinHttpWebSocketReceive(
                        self.shared.ws,
                        temp.as_mut_ptr() as *mut c_void,
                        temp.len() as u32,
                        &mut bytes_read,
                        &mut buf_type,
                    )
                };
                if err != 0 || buf_type == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                    self.shared.closed.store(true, Ordering::Relaxed);
                    return Ok(0);
                }
                if bytes_read > 0 {
                    temp.truncate(bytes_read as usize);
                    self.buf = temp;
                    self.pos = 0;
                }
            }
            let avail = self.buf.len() - self.pos;
            let n = avail.min(out.len());
            out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
            self.pos += n;
            Ok(n)
        }
    }

    struct WinWsWriter {
        shared: Arc<SharedWs>,
    }

    impl Write for WinWsWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.shared.closed.load(Ordering::Relaxed) {
                return Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "wss closed"));
            }
            let _guard = self.shared.send_lock.lock().map_err(|_| std::io::Error::other("lock"))?;
            let err = unsafe {
                WinHttpWebSocketSend(
                    self.shared.ws,
                    WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE,
                    buf.as_ptr() as *const c_void,
                    buf.len() as u32,
                )
            };
            if err != 0 {
                self.shared.closed.store(true, Ordering::Relaxed);
                return Err(std::io::Error::other(format!("WinHttpWebSocketSend error {err}")));
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub fn connect_wss(
        url: &ParsedUrl,
    ) -> Result<(Box<dyn Read + Send>, Box<dyn Write + Send>, Arc<dyn Fn() + Send + Sync>), String> {
        unsafe {
            let agent = wide("DigimonReDigitizeReCode-UDS/1.0");
            let session = WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            );
            if session.is_null() {
                return Err("WinHttpOpen failed".into());
            }
            // Receive timeout 0 (infinite) for persistent room socket; connect timeout 6s
            let _ = WinHttpSetTimeouts(session, 5000, 6000, 10000, 0);
            let host_w = wide(&url.host);
            let conn = WinHttpConnect(session, host_w.as_ptr(), url.port, 0);
            if conn.is_null() {
                let _ = WinHttpCloseHandle(session);
                return Err(format!("WinHttpConnect failed for {}", url.host));
            }
            let verb_w = wide("GET");
            let path_w = wide(&url.path_and_query);
            let flags = if url.secure { WINHTTP_FLAG_SECURE } else { 0 };
            let req = WinHttpOpenRequest(
                conn,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                flags,
            );
            if req.is_null() {
                let _ = WinHttpCloseHandle(conn);
                let _ = WinHttpCloseHandle(session);
                return Err("WinHttpOpenRequest failed".into());
            }
            if WinHttpSetOption(req, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, std::ptr::null(), 0) == 0 {
                let _ = WinHttpCloseHandle(req);
                let _ = WinHttpCloseHandle(conn);
                let _ = WinHttpCloseHandle(session);
                return Err("WinHttpSetOption(UPGRADE_TO_WEB_SOCKET) failed".into());
            }
            if WinHttpSendRequest(req, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(req, std::ptr::null_mut()) == 0
            {
                let _ = WinHttpCloseHandle(req);
                let _ = WinHttpCloseHandle(conn);
                let _ = WinHttpCloseHandle(session);
                return Err(format!("WebSocket TLS handshake failed for {}", url.host));
            }
            let ws = WinHttpWebSocketCompleteUpgrade(req, 0);
            let _ = WinHttpCloseHandle(req);
            if ws.is_null() {
                let _ = WinHttpCloseHandle(conn);
                let _ = WinHttpCloseHandle(session);
                return Err("WinHttpWebSocketCompleteUpgrade failed".into());
            }
            let shared = Arc::new(SharedWs {
                session,
                conn,
                ws,
                closed: AtomicBool::new(false),
                send_lock: Mutex::new(()),
            });
            let closer_shared = shared.clone();
            let closer: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
                closer_shared.shutdown();
            });
            Ok((
                Box::new(WinWsReader { shared: shared.clone(), buf: Vec::new(), pos: 0 }),
                Box::new(WinWsWriter { shared }),
                closer,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip_and_url_parse() {
        let sample = b"Digimon Re:Digitize Re:Code Colosseum 00040000000AFC00";
        let enc = base64_encode(sample);
        let dec = base64_decode(&enc).unwrap();
        assert_eq!(dec, sample);

        let u = ParsedUrl::parse("wss://colosseum.digimonrevival.com/ws/uds?room=global", true).unwrap();
        assert!(u.secure);
        assert_eq!(u.host, "colosseum.digimonrevival.com");
        assert_eq!(u.port, 443);
        assert_eq!(u.path_and_query, "/ws/uds?room=global");
    }
}
