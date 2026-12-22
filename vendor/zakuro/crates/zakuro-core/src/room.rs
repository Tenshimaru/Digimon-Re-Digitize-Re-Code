//! rooms, where consoles on different computers meet for local wireless
//! a room is a server every member keeps a TCP connection to, it hands out MACs and passes what one sends to its target or everyone else
//! what goes thru is the members' business, the room never peeks

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub type Mac = [u8; 6];
/// every member of the room
pub const BROADCAST: Mac = [0xFF; 6];
/// the port a room listens on unless told otherwise
pub const DEFAULT_PORT: u16 = 24873;
/// UDP broadcast discovery port for zero-config LAN Wireless rooms
pub const DISCOVER_PORT: u16 = 24874;
const DISCOVER_MAGIC: &[u8] = b"RECODE_UDS_DISCOVER_V1";
const DISCOVER_REPLY_PREFIX: &[u8] = b"RECODE_UDS_HERE_V1:";
/// rooms and members on another version don't meet
const VERSION: u32 = 1;
/// biggest message, a beacon or packet w/ room to spare
const LARGEST: usize = 64 * 1024;
/// how long joining waits for the room to answer
const PATIENCE: Duration = Duration::from_secs(5);

/// someone in a room and the game they play
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub nickname: String,
    pub mac: Mac,
    pub game: String,
}

#[derive(Serialize, Deserialize)]
enum ToRoom {
    Hello { version: u32, nickname: String, password: String },
    /// the game the member plays now, none when nothing
    Playing(String),
    Packet { to: Mac, body: Vec<u8> },
}

#[derive(Serialize, Deserialize)]
enum FromRoom {
    Welcome { mac: Mac, name: String },
    Refused(String),
    Members(Vec<Member>),
    Packet { from: Mac, body: Vec<u8> },
}

fn write<T: Serialize>(stream: &mut impl Write, message: &T) -> std::io::Result<()> {
    let body = postcard::to_allocvec(message).map_err(std::io::Error::other)?;
    let mut framed = Vec::with_capacity(4 + body.len());
    framed.extend_from_slice(&(body.len() as u32).to_le_bytes());
    framed.extend_from_slice(&body);
    stream.write_all(&framed)
}

fn read<T: DeserializeOwned>(stream: &mut impl Read) -> std::io::Result<T> {
    let mut length = [0u8; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > LARGEST {
        return Err(std::io::Error::other("a message too large for a room"));
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body)?;
    postcard::from_bytes(&body).map_err(std::io::Error::other)
}

/// a room this program holds open for others
pub struct Server {
    port: u16,
    stop: Arc<AtomicBool>,
    seats: Arc<Mutex<Seats>>,
}

struct Seats {
    name: String,
    password: String,
    most: usize,
    /// the members and the stream each is written thru
    taken: Vec<(Member, Arc<Mutex<TcpStream>>)>,
    /// last part of the next MAC handed out
    next: u32,
}

impl Seats {
    fn members(&self) -> Vec<Member> {
        self.taken.iter().map(|(member, _)| member.clone()).collect()
    }

    /// tells everyone who's in the room
    fn announce(&self) {
        let members = FromRoom::Members(self.members());
        for (_, stream) in &self.taken {
            if let Ok(mut stream) = stream.lock() {
                let _ = write(&mut *stream, &members);
            }
        }
    }
}

impl Server {
    /// opens a room on port (0 for any free one) for up to most members
    pub fn start(port: u16, name: &str, password: &str, most: usize) -> std::io::Result<Server> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let seats = Arc::new(Mutex::new(Seats {
            name: name.to_owned(),
            password: password.to_owned(),
            most: most.max(2),
            taken: Vec::new(),
            next: 1,
        }));
        let (stopping, room) = (stop.clone(), seats.clone());
        std::thread::Builder::new().name("room".into()).spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, address)) => {
                        let (stopping, room) = (stopping.clone(), room.clone());
                        let _ = std::thread::Builder::new()
                            .name("room member".into())
                            .spawn(move || seat(stream, address.to_string(), &room, &stopping));
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                    Err(error) => {
                        log::warn!("the room stopped taking members, {error}");
                        break;
                    }
                }
            }
        })?;
        // Zero-config LAN UDP discovery responder so local peers find this room automatically
        let stop_udp = stop.clone();
        let udp_room_name = name.to_owned();
        let _ = std::thread::Builder::new().name("room-lan-beacon".into()).spawn(move || {
            let Ok(udp) = std::net::UdpSocket::bind(("0.0.0.0", DISCOVER_PORT)) else { return };
            let _ = udp.set_read_timeout(Some(Duration::from_millis(200)));
            let mut buf = [0u8; 128];
            while !stop_udp.load(Ordering::Relaxed) {
                if let Ok((n, peer)) = udp.recv_from(&mut buf) {
                    if &buf[..n] == DISCOVER_MAGIC {
                        let reply = format!(
                            "{}{port}:{udp_room_name}",
                            std::str::from_utf8(DISCOVER_REPLY_PREFIX).unwrap_or("")
                        );
                        let _ = udp.send_to(reply.as_bytes(), peer);
                    }
                }
            }
        });
        log::info!("room {name} open on port {port}");
        Ok(Server { port, stop, seats })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn members(&self) -> Vec<Member> {
        self.seats.lock().map(|seats| seats.members()).unwrap_or_default()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(seats) = self.seats.lock() {
            for (_, stream) in &seats.taken {
                if let Ok(stream) = stream.lock() {
                    let _ = stream.shutdown(Shutdown::Both);
                }
            }
        }
    }
}

/// a member's stay in the room, hello to leaving
fn seat(mut stream: TcpStream, address: String, seats: &Mutex<Seats>, stop: &AtomicBool) {
    // on windows a stream inherits the listener's nonblocking, the member would vanish at the first read w/ nothing to read yet
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(PATIENCE));
    let Ok(ToRoom::Hello { version, nickname, password }) = read(&mut stream) else { return };
    let _ = stream.set_read_timeout(None);
    let Ok(writer) = stream.try_clone() else { return };
    let writer = Arc::new(Mutex::new(writer));
    let mac = {
        let Ok(mut room) = seats.lock() else { return };
        let refusal = if version != VERSION {
            Some("the room requires a matching Re:Code protocol version".to_owned())
        } else if !room.password.is_empty() && password != room.password {
            Some("the password is wrong".to_owned())
        } else if room.taken.len() >= room.most {
            Some("the room is full".to_owned())
        } else if room.taken.iter().any(|(member, _)| member.nickname == nickname) {
            Some("someone in the room has that nickname".to_owned())
        } else {
            None
        };
        if let Some(reason) = refusal {
            let _ = write(&mut stream, &FromRoom::Refused(reason));
            return;
        }
        // locally administered addrs, Z and K, then the member's number
        let number = room.next;
        room.next += 1;
        let mac = [0x02, 0x5A, 0x4B, (number >> 16) as u8, (number >> 8) as u8, number as u8];
        let welcome = FromRoom::Welcome { mac, name: room.name.clone() };
        if write(&mut stream, &welcome).is_err() {
            return;
        }
        room.taken.push((Member { nickname: nickname.clone(), mac, game: String::new() }, writer));
        room.announce();
        mac
    };
    log::info!("{nickname} joined the room from {address}");
    while !stop.load(Ordering::Relaxed) {
        let Ok(message) = read::<ToRoom>(&mut stream) else { break };
        let Ok(mut room) = seats.lock() else { break };
        match message {
            ToRoom::Packet { to, body } => {
                let packet = FromRoom::Packet { from: mac, body };
                for (member, stream) in &room.taken {
                    if member.mac != mac && (to == BROADCAST || member.mac == to) {
                        if let Ok(mut stream) = stream.lock() {
                            let _ = write(&mut *stream, &packet);
                        }
                    }
                }
            }
            ToRoom::Playing(game) => {
                if let Some((member, _)) = room.taken.iter_mut().find(|(member, _)| member.mac == mac) {
                    member.game = game;
                }
                room.announce();
            }
            ToRoom::Hello { .. } => {}
        }
    }
    if let Ok(mut room) = seats.lock() {
        room.taken.retain(|(member, _)| member.mac != mac);
        room.announce();
    }
    log::info!("{nickname} left the room");
}

/// what the room connection and the console's side share
struct Shared {
    mac: Mac,
    room: String,
    open: AtomicBool,
    members: Mutex<Vec<Member>>,
    /// what came for the console and from whom, oldest first
    inbox: Mutex<VecDeque<(Mac, Vec<u8>)>>,
}

/// Broadcasts a 250ms LAN discovery probe on `DISCOVER_PORT` and returns `"ip:port"` if a local room answers.
pub fn discover_lan_room() -> Option<String> {
    let udp = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    let _ = udp.set_broadcast(true);
    let _ = udp.set_read_timeout(Some(Duration::from_millis(250)));
    let _ = udp.send_to(DISCOVER_MAGIC, ("255.255.255.255", DISCOVER_PORT));
    let _ = udp.send_to(DISCOVER_MAGIC, ("127.0.0.1", DISCOVER_PORT));
    let mut buf = [0u8; 256];
    let (n, peer) = udp.recv_from(&mut buf).ok()?;
    let text = std::str::from_utf8(&buf[..n]).ok()?;
    let rest = text.strip_prefix(std::str::from_utf8(DISCOVER_REPLY_PREFIX).ok()?)?;
    let port_str = rest.split(':').next()?;
    let port: u16 = port_str.parse().ok()?;
    Some(format!("{}:{port}", peer.ip()))
}

/// this program in a room (backed by either raw TCP or TLS WebSocket `/ws/uds`)
pub struct Connection {
    closer: Arc<dyn Fn() + Send + Sync>,
    outbox: Sender<ToRoom>,
    shared: Arc<Shared>,
}

impl Connection {
    /// joins the room at address (`host:port`, `wss://.../ws/uds`, `ws://...`, `"lan"`, or `"auto"`) as nickname
    pub fn join(address: &str, nickname: &str, password: &str) -> Result<Connection, String> {
        let trimmed = address.trim();
        if trimmed.eq_ignore_ascii_case("lan") {
            let found = discover_lan_room().ok_or_else(|| "no local LAN Wireless room found on UDP 24874".to_owned())?;
            return Self::join_tcp(&found, nickname, password);
        }
        if trimmed.eq_ignore_ascii_case("auto") {
            if let Some(lan_addr) = discover_lan_room() {
                if let Ok(conn) = Self::join_tcp(&lan_addr, nickname, password) {
                    return Ok(conn);
                }
            }
            return Self::join_ws("wss://colosseum.digimonrevival.com/ws/uds", nickname, password);
        }
        if trimmed.starts_with("wss://") || trimmed.starts_with("ws://") {
            return Self::join_ws(trimmed, nickname, password);
        }
        match Self::join_tcp(trimmed, nickname, password) {
            Ok(conn) => Ok(conn),
            Err(tcp_err) => {
                // Automatic WebSocket TLS :443 upgrade when connecting to digimonrevival.com behind VCN/NAT firewalls
                let host_only = trimmed.split(':').next().unwrap_or(trimmed);
                if host_only.ends_with("digimonrevival.com") {
                    let ws_url = format!("wss://{host_only}/ws/uds");
                    log::info!("TCP {trimmed} unreachable ({tcp_err}), upgrading to {ws_url}");
                    Self::join_ws(&ws_url, nickname, password)
                } else {
                    Err(tcp_err)
                }
            }
        }
    }

    fn join_ws(ws_url: &str, nickname: &str, password: &str) -> Result<Connection, String> {
        let (reader, writer, closer) = crate::winhttp_net::connect_websocket(ws_url)?;
        Self::handshake_and_spawn(reader, writer, closer, ws_url, nickname, password)
    }

    fn join_tcp(address: &str, nickname: &str, password: &str) -> Result<Connection, String> {
        let target = address
            .to_socket_addrs()
            .map_err(|error| format!("{address} is not an address, {error}"))?
            .next()
            .ok_or_else(|| format!("{address} is not an address"))?;
        let stream = TcpStream::connect_timeout(&target, PATIENCE)
            .map_err(|error| format!("could not reach {address}, {error}"))?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(PATIENCE)).map_err(|error| error.to_string())?;
        let writer = stream.try_clone().map_err(|error| error.to_string())?;
        let close_handle = stream.try_clone().map_err(|error| error.to_string())?;
        let closer: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let _ = close_handle.shutdown(Shutdown::Both);
        });
        let conn = Self::handshake_and_spawn(
            Box::new(stream.try_clone().map_err(|e| e.to_string())?),
            Box::new(writer),
            closer,
            address,
            nickname,
            password,
        )?;
        let _ = stream.set_read_timeout(None);
        Ok(conn)
    }

    fn handshake_and_spawn(
        mut reader: Box<dyn Read + Send>,
        mut writer: Box<dyn Write + Send>,
        closer: Arc<dyn Fn() + Send + Sync>,
        label: &str,
        nickname: &str,
        password: &str,
    ) -> Result<Connection, String> {
        let hello = ToRoom::Hello {
            version: VERSION,
            nickname: nickname.to_owned(),
            password: password.to_owned(),
        };
        write(&mut writer, &hello).map_err(|error| format!("could not greet {label}, {error}"))?;
        let (mac, room) = match read::<FromRoom>(&mut reader) {
            Ok(FromRoom::Welcome { mac, name }) => (mac, name),
            Ok(FromRoom::Refused(reason)) => return Err(format!("the room turned you away, {reason}")),
            Ok(_) => return Err("the room answered something else".into()),
            Err(error) => return Err(format!("the room did not answer, {error}")),
        };
        let shared = Arc::new(Shared {
            mac,
            room,
            open: AtomicBool::new(true),
            members: Mutex::new(Vec::new()),
            inbox: Mutex::new(VecDeque::new()),
        });

        let (outbox, outgoing) = channel::<ToRoom>();
        let sending = shared.clone();
        std::thread::Builder::new()
            .name("room sending".into())
            .spawn(move || {
                for message in outgoing {
                    if write(&mut writer, &message).is_err() {
                        sending.open.store(false, Ordering::Relaxed);
                        break;
                    }
                }
            })
            .map_err(|error| error.to_string())?;
        let receiving = shared.clone();
        std::thread::Builder::new()
            .name("room receiving".into())
            .spawn(move || {
                while let Ok(message) = read::<FromRoom>(&mut reader) {
                    match message {
                        FromRoom::Members(members) => {
                            if let Ok(mut known) = receiving.members.lock() {
                                *known = members;
                            }
                        }
                        FromRoom::Packet { from, body } => {
                            if let Ok(mut inbox) = receiving.inbox.lock() {
                                if inbox.len() >= 4096 {
                                    inbox.pop_front();
                                }
                                inbox.push_back((from, body));
                            }
                        }
                        FromRoom::Welcome { .. } | FromRoom::Refused(_) => {}
                    }
                }
                receiving.open.store(false, Ordering::Relaxed);
                log::info!("left the room");
            })
            .map_err(|error| error.to_string())?;
        log::info!("joined the room {} as {nickname}", shared.room);
        Ok(Connection { closer, outbox, shared })
    }

    /// the room's name
    pub fn room(&self) -> &str {
        &self.shared.room
    }

    pub fn mac(&self) -> Mac {
        self.shared.mac
    }

    pub fn open(&self) -> bool {
        self.shared.open.load(Ordering::Relaxed)
    }

    pub fn members(&self) -> Vec<Member> {
        self.shared.members.lock().map(|members| members.clone()).unwrap_or_default()
    }

    /// tells the room what game this member plays, none for none
    pub fn playing(&self, game: &str) {
        let _ = self.outbox.send(ToRoom::Playing(game.to_owned()));
    }

    /// the console's way into the room, leaves what came b4 it
    pub fn link(&self) -> Link {
        if let Ok(mut inbox) = self.shared.inbox.lock() {
            inbox.clear();
        }
        Link { outbox: self.outbox.clone(), shared: self.shared.clone() }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.shared.open.store(false, Ordering::Relaxed);
        (self.closer)();
    }
}

/// what the console sends into a room and takes out of it
#[derive(Clone)]
pub struct Link {
    outbox: Sender<ToRoom>,
    shared: Arc<Shared>,
}

impl Link {
    pub fn mac(&self) -> Mac {
        self.shared.mac
    }

    /// is the room still there
    pub fn open(&self) -> bool {
        self.shared.open.load(Ordering::Relaxed)
    }

    /// sends body to the member at the addr, or everyone
    pub fn send(&self, to: Mac, body: Vec<u8>) {
        let _ = self.outbox.send(ToRoom::Packet { to, body });
    }

    /// what came since the last call and from whom
    pub fn receive(&self) -> Vec<(Mac, Vec<u8>)> {
        self.shared.inbox.lock().map(|mut inbox| inbox.drain(..).collect()).unwrap_or_default()
    }

    /// a link w/ no room behind it, hands sends to the other end of the pair, for two consoles in one program
    pub fn pair() -> (Link, Link) {
        let make = |mac: Mac| {
            Arc::new(Shared {
                mac,
                room: "pair".into(),
                open: AtomicBool::new(true),
                members: Mutex::new(Vec::new()),
                inbox: Mutex::new(VecDeque::new()),
            })
        };
        let (first, second) = (make([0x02, 0x5A, 0x4B, 0, 0, 1]), make([0x02, 0x5A, 0x4B, 0, 0, 2]));
        let carry = |from: Arc<Shared>, to: Arc<Shared>| {
            let (outbox, outgoing) = channel::<ToRoom>();
            std::thread::spawn(move || {
                for message in outgoing {
                    if let ToRoom::Packet { to: address, body } = message {
                        if address == BROADCAST || address == to.mac {
                            if let Ok(mut inbox) = to.inbox.lock() {
                                inbox.push_back((from.mac, body));
                            }
                        }
                    }
                }
            });
            outbox
        };
        let first_link = Link { outbox: carry(first.clone(), second.clone()), shared: first.clone() };
        let second_link = Link { outbox: carry(second.clone(), first.clone()), shared: second };
        (first_link, second_link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// two room members get their own addrs, see each other, and what one sends (direct or to everyone) reaches only the other
    #[test]
    fn a_room_passes_packets_between_members() {
        let server = Server::start(0, "test", "", 4).unwrap();
        let address = format!("127.0.0.1:{}", server.port());
        let first = Connection::join(&address, "first", "").unwrap();
        let second = Connection::join(&address, "second", "").unwrap();
        assert_ne!(first.mac(), second.mac());
        assert!(Connection::join(&address, "first", "").is_err(), "a nickname taken");

        let (to_first, to_second) = (first.link(), second.link());
        to_first.send(second.mac(), b"hello".to_vec());
        to_second.send(BROADCAST, b"all".to_vec());
        let wait = |link: &Link| {
            for _ in 0..200 {
                let got = link.receive();
                if !got.is_empty() {
                    return got;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Vec::new()
        };
        assert_eq!(wait(&to_second), vec![(first.mac(), b"hello".to_vec())]);
        assert_eq!(wait(&to_first), vec![(second.mac(), b"all".to_vec())]);
        for _ in 0..200 {
            if first.members().len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(first.members().len(), 2);
        drop(second);
        for _ in 0..200 {
            if first.members().len() == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(server.members().len(), 1);
    }

    /// Verifies live TLS WebSocket (:443) UDS frame relay against `wss://colosseum.digimonrevival.com/ws/uds`
    /// when reachable from the host machine.
    #[test]
    fn wss_colosseum_relay_exchanges_uds_frames() {
        let Ok(first) = Connection::join("wss://colosseum.digimonrevival.com/ws/uds", "Taiga", "") else {
            // Skip gracefully in air-gapped CI without outbound internet
            return;
        };
        let second = Connection::join("wss://colosseum.digimonrevival.com/ws/uds", "Mirei", "")
            .expect("second WSS client connects to Colosseum relay");
        assert_ne!(first.mac(), second.mac());

        let link_a = first.link();
        let link_b = second.link();
        let probe = b"RECODE_COLOSSEUM_UDS_WSS_OK".to_vec();
        link_a.send(second.mac(), probe.clone());

        let mut received = None;
        for _ in 0..200 {
            for (src, payload) in link_b.receive() {
                if src == first.mac() && payload == probe {
                    received = Some(payload);
                    break;
                }
            }
            if received.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(received.as_deref(), Some(probe.as_slice()));
    }
}
