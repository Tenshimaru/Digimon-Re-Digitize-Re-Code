//! soc:U non-blocking BSD socket service for 3DS Online Colosseum and LAN/Internet play.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::Duration;

use zakuro_common::result::errors;

use crate::kernel::ipc::{CommandBuffer, Descriptor, Header};
use crate::System;

const AF_INET: u32 = 2;
const SOCK_STREAM: u32 = 1;
const SOCK_DGRAM: u32 = 2;

const CTR_EAGAIN: i32 = -6;
const CTR_EINPROGRESS: i32 = -26;
const CTR_EBADF: i32 = -8;
const CTR_EINVAL: i32 = -28;

enum HostSocket {
    Tcp { stream: Option<TcpStream>, nonblocking: bool },
    Udp { sock: UdpSocket, nonblocking: bool },
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct SocState {
    initialized: bool,
    next_fd: u32,
    #[serde(skip)]
    sockets: BTreeMap<u32, HostSocket>,
}

pub fn online_enabled() -> bool {
    if std::env::var("DECODE_VANILLA").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) {
        return false;
    }
    for key in ["DECODE_ONLINE", "DECODE_COLOSSEUM_ONLINE"] {
        if let Ok(v) = std::env::var(key) {
            let t = v.trim();
            if !t.is_empty() {
                return !(t == "0" || t.eq_ignore_ascii_case("false") || t.eq_ignore_ascii_case("off"));
            }
        }
    }
    false
}

fn parse_ctr_sockaddr(bytes: &[u8]) -> Option<SocketAddrV4> {
    if bytes.len() < 8 {
        return None;
    }
    // 3DS sockaddr_in: u8 sa_len (8), u8 sin_family (2), u16_be sin_port, [u8; 4] sin_addr
    let port = u16::from_be_bytes([bytes[2], bytes[3]]);
    let ip = Ipv4Addr::new(bytes[4], bytes[5], bytes[6], bytes[7]);
    Some(SocketAddrV4::new(ip, port))
}

fn encode_ctr_sockaddr(addr: SocketAddrV4) -> [u8; 8] {
    let mut out = [0u8; 8];
    out[0] = 8;
    out[1] = AF_INET as u8;
    out[2..4].copy_from_slice(&addr.port().to_be_bytes());
    out[4..8].copy_from_slice(&addr.ip().octets());
    out
}

fn map_io_err(e: &std::io::Error) -> i32 {
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => CTR_EAGAIN,
        _ => -1,
    }
}

pub fn handle(system: &mut System, buffer: &CommandBuffer, header: Header) -> bool {
    let command = header.command_id();
    match command {
        // InitializeSockets / ShutdownSockets
        0x0001 => {
            system.services.soc.initialized = true;
            if system.services.soc.next_fd < 3 {
                system.services.soc.next_fd = 3;
            }
            buffer.reply(&mut system.memory, command, &[]);
            true
        }
        0x0019 => {
            system.services.soc.sockets.clear();
            system.services.soc.initialized = false;
            buffer.reply(&mut system.memory, command, &[]);
            true
        }
        // CloseSockets / Gethostid
        0x0016 => {
            let ip_num = if online_enabled() {
                u32::from_be_bytes([127, 0, 0, 1])
            } else {
                0
            };
            buffer.reply(&mut system.memory, command, &[ip_num]);
            true
        }
        _ if !online_enabled() => {
            if command == 0x000B {
                buffer.reply(&mut system.memory, command, &[0]);
                return true;
            }
            buffer.reply_error(&mut system.memory, command, errors::NOT_CONNECTED.0);
            true
        }
        // Socket(domain, type, protocol) -> [result, fd_or_neg_errno]
        0x0002 => {
            let domain = buffer.get(&mut system.memory, 1);
            let sock_type = buffer.get(&mut system.memory, 2);
            if domain != AF_INET {
                buffer.reply(&mut system.memory, command, &[CTR_EINVAL as u32]);
                return true;
            }
            let fd = system.services.soc.next_fd.max(3);
            system.services.soc.next_fd = fd + 1;
            let created = match sock_type {
                SOCK_STREAM => Some(HostSocket::Tcp { stream: None, nonblocking: false }),
                SOCK_DGRAM => UdpSocket::bind("0.0.0.0:0")
                    .ok()
                    .map(|sock| HostSocket::Udp { sock, nonblocking: false }),
                _ => None,
            };
            match created {
                Some(s) => {
                    system.services.soc.sockets.insert(fd, s);
                    buffer.reply(&mut system.memory, command, &[fd]);
                }
                None => buffer.reply(&mut system.memory, command, &[CTR_EINVAL as u32]),
            }
            true
        }
        // Bind(fd, addr_len, pid_desc, pid, static_desc, addr_ptr)
        0x0005 => {
            let fd = buffer.get(&mut system.memory, 1);
            let addr_len = buffer.get(&mut system.memory, 2).min(32) as usize;
            let total = 1 + header.normal_params() + header.translate_params();
            let addr_ptr = if total >= 2 { buffer.get(&mut system.memory, total - 1) } else { 0 };
            let mut raw = vec![0u8; addr_len];
            if addr_ptr != 0 && addr_len > 0 {
                system.memory.read_bytes(addr_ptr, &mut raw);
            }
            let res = match (system.services.soc.sockets.get_mut(&fd), parse_ctr_sockaddr(&raw)) {
                (Some(HostSocket::Udp { sock, nonblocking }), Some(sa)) => match UdpSocket::bind(sa) {
                    Ok(bound) => {
                        let _ = bound.set_nonblocking(*nonblocking);
                        *sock = bound;
                        0i32
                    }
                    Err(_) => 0i32,
                },
                (Some(HostSocket::Tcp { .. }), _) => 0i32,
                _ => CTR_EBADF,
            };
            buffer.reply(&mut system.memory, command, &[res as u32]);
            true
        }
        // Connect(fd, addr_len, pid_desc, pid, static_desc, addr_ptr)
        0x0006 => {
            let fd = buffer.get(&mut system.memory, 1);
            let addr_len = buffer.get(&mut system.memory, 2).min(32) as usize;
            let total = 1 + header.normal_params() + header.translate_params();
            let addr_ptr = if total >= 2 { buffer.get(&mut system.memory, total - 1) } else { 0 };
            let mut raw = vec![0u8; addr_len];
            if addr_ptr != 0 && addr_len > 0 {
                system.memory.read_bytes(addr_ptr, &mut raw);
            }
            let errno = match (system.services.soc.sockets.get_mut(&fd), parse_ctr_sockaddr(&raw)) {
                (Some(HostSocket::Tcp { stream, nonblocking }), Some(sa)) => {
                    match TcpStream::connect_timeout(&SocketAddr::V4(sa), Duration::from_secs(3)) {
                        Ok(s) => {
                            let _ = s.set_nodelay(true);
                            let _ = s.set_nonblocking(*nonblocking);
                            *stream = Some(s);
                            0
                        }
                        Err(_) if *nonblocking => CTR_EINPROGRESS,
                        Err(e) => map_io_err(&e),
                    }
                }
                (Some(HostSocket::Udp { sock, .. }), Some(sa)) => {
                    if sock.connect(sa).is_ok() { 0 } else { -1 }
                }
                _ => CTR_EBADF,
            };
            buffer.reply(&mut system.memory, command, &[errno as u32]);
            true
        }
        // RecvFromOther / RecvFrom
        0x0007 | 0x0008 => {
            let fd = buffer.get(&mut system.memory, 1);
            let buf_len = buffer.get(&mut system.memory, 2).min(0x10_000) as usize;
            let total = 1 + header.normal_params() + header.translate_params();
            let dst_ptr = if total >= 2 { buffer.get(&mut system.memory, total - 1) } else { 0 };
            let dst_desc = if total >= 2 { buffer.get(&mut system.memory, total - 2) } else { 0 };
            let mut tmp = vec![0u8; buf_len];
            let mut from_sa = [0u8; 8];
            let ret: i32 = match system.services.soc.sockets.get_mut(&fd) {
                Some(HostSocket::Tcp { stream: Some(s), .. }) => match s.read(&mut tmp) {
                    Ok(n) => n as i32,
                    Err(e) => map_io_err(&e),
                },
                Some(HostSocket::Udp { sock, .. }) => match sock.recv_from(&mut tmp) {
                    Ok((n, SocketAddr::V4(sa))) => {
                        from_sa = encode_ctr_sockaddr(sa);
                        n as i32
                    }
                    Ok((n, _)) => n as i32,
                    Err(e) => map_io_err(&e),
                },
                _ => CTR_EBADF,
            };
            if ret > 0 && dst_ptr != 0 {
                system.memory.write_bytes(dst_ptr, &tmp[..ret as usize]);
            }
            let tls = system.kernel.current().map_or(0, |t| t.tls);
            let (sb_ptr, sb_cap) = buffer.static_buffer(&mut system.memory, tls, 0);
            if sb_ptr != 0 && sb_cap >= 8 {
                system.memory.write_bytes(sb_ptr, &from_sa);
            }
            buffer.set(&mut system.memory, 0, Header::new(command, 2, 4).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, ret as u32);
            buffer.set(&mut system.memory, 3, Descriptor::static_buffer(8, 0));
            buffer.set(&mut system.memory, 4, sb_ptr);
            buffer.set(&mut system.memory, 5, dst_desc);
            buffer.set(&mut system.memory, 6, dst_ptr);
            true
        }
        // SendToOther / SendTo
        0x0009 | 0x000A => {
            let fd = buffer.get(&mut system.memory, 1);
            let buf_len = buffer.get(&mut system.memory, 2).min(0x10_000) as usize;
            let addr_len = buffer.get(&mut system.memory, 4).min(32) as usize;
            let first_tr = 1 + header.normal_params();
            // Find input buffers among translate descriptors
            let mut ptrs = Vec::new();
            let mut idx = 0;
            while idx + 1 < header.translate_params() {
                let d = buffer.get(&mut system.memory, first_tr + idx);
                let p = buffer.get(&mut system.memory, first_tr + idx + 1);
                if (d & 0xF) != 0 {
                    ptrs.push(p);
                }
                idx += 2;
            }
            let data_ptr = ptrs.first().copied().unwrap_or(0);
            let addr_ptr = if ptrs.len() > 1 { ptrs[1] } else { 0 };
            let mut payload = vec![0u8; buf_len];
            if data_ptr != 0 && buf_len > 0 {
                system.memory.read_bytes(data_ptr, &mut payload);
            }
            let mut addr_raw = vec![0u8; addr_len];
            if addr_ptr != 0 && addr_len > 0 {
                system.memory.read_bytes(addr_ptr, &mut addr_raw);
            }
            let ret: i32 = match system.services.soc.sockets.get_mut(&fd) {
                Some(HostSocket::Tcp { stream: Some(s), .. }) => match s.write(&payload) {
                    Ok(n) => n as i32,
                    Err(e) => map_io_err(&e),
                },
                Some(HostSocket::Udp { sock, .. }) => {
                    if let Some(sa) = parse_ctr_sockaddr(&addr_raw) {
                        sock.send_to(&payload, sa).map(|n| n as i32).unwrap_or_else(|e| map_io_err(&e))
                    } else {
                        sock.send(&payload).map(|n| n as i32).unwrap_or_else(|e| map_io_err(&e))
                    }
                }
                _ => CTR_EBADF,
            };
            buffer.reply(&mut system.memory, command, &[ret as u32]);
            true
        }
        // Close(fd)
        0x000B => {
            let fd = buffer.get(&mut system.memory, 1);
            system.services.soc.sockets.remove(&fd);
            buffer.reply(&mut system.memory, command, &[0]);
            true
        }
        // Shutdown(fd, how)
        0x000C => {
            let fd = buffer.get(&mut system.memory, 1);
            if let Some(HostSocket::Tcp { stream: Some(s), .. }) = system.services.soc.sockets.get(&fd) {
                let _ = s.shutdown(Shutdown::Both);
            }
            buffer.reply(&mut system.memory, command, &[0]);
            true
        }
        // GetHostByName
        0x000D => {
            let name_len = buffer.get(&mut system.memory, 1).min(255) as usize;
            let name_ptr = buffer.get(&mut system.memory, 4);
            let mut raw_name = vec![0u8; name_len];
            if name_ptr != 0 && name_len > 0 {
                system.memory.read_bytes(name_ptr, &mut raw_name);
            }
            let host = raw_name
                .split(|&b| b == 0)
                .next()
                .and_then(|s| std::str::from_utf8(s).ok())
                .unwrap_or("");
            // Redirect legacy Nintendo NEX hostnames to colosseum.digimonrevival.com when online
            let effective_host = if host.contains("nintendowifi.net") || host.contains("nintendo.net") || host.is_empty() {
                "colosseum.digimonrevival.com"
            } else {
                host
            };
            let ipv4 = format!("{effective_host}:80")
                .to_socket_addrs()
                .ok()
                .and_then(|mut it| {
                    it.find_map(|sa| match sa.ip() {
                        IpAddr::V4(v4) => Some(v4),
                        IpAddr::V6(_) => None,
                    })
                })
                .unwrap_or(Ipv4Addr::new(144, 22, 252, 251));
            let tls = system.kernel.current().map_or(0, |t| t.tls);
            let (out_ptr, out_cap) = buffer.static_buffer(&mut system.memory, tls, 0);
            let mut hostent = vec![0u8; out_cap.min(0x100) as usize];
            if hostent.len() >= 24 {
                hostent[12..16].copy_from_slice(&(AF_INET as u16 as u32).to_le_bytes());
                hostent[16..20].copy_from_slice(&4u32.to_le_bytes());
                hostent[20..24].copy_from_slice(&ipv4.octets());
            }
            if out_ptr != 0 && !hostent.is_empty() {
                system.memory.write_bytes(out_ptr, &hostent);
            }
            buffer.set(&mut system.memory, 0, Header::new(command, 2, 2).0);
            buffer.set(&mut system.memory, 1, 0);
            buffer.set(&mut system.memory, 2, 0);
            buffer.set(&mut system.memory, 3, Descriptor::static_buffer(hostent.len() as u32, 0));
            buffer.set(&mut system.memory, 4, out_ptr);
            true
        }
        // GetSockOpt / SetSockOpt / Fcntl(0x0013) / Poll(0x0014) / GetSockName(0x0017) / GetNetworkOpt(0x001F)
        0x0011..=0x0015 | 0x0017 | 0x0018 | 0x001F => {
            if command == 0x0013 {
                // Fcntl(fd, cmd, val): O_NONBLOCK = 4 on 3DS
                let fd = buffer.get(&mut system.memory, 1);
                let fcmd = buffer.get(&mut system.memory, 2);
                let val = buffer.get(&mut system.memory, 3);
                if fcmd == 4 {
                    let nb = (val & 4) != 0;
                    if let Some(sock) = system.services.soc.sockets.get_mut(&fd) {
                        match sock {
                            HostSocket::Tcp { stream, nonblocking } => {
                                *nonblocking = nb;
                                if let Some(s) = stream {
                                    let _ = s.set_nonblocking(nb);
                                }
                            }
                            HostSocket::Udp { sock, nonblocking } => {
                                *nonblocking = nb;
                                let _ = sock.set_nonblocking(nb);
                            }
                        }
                    }
                }
            }
            buffer.reply(&mut system.memory, command, &[0]);
            true
        }
        _ => false,
    }
}
