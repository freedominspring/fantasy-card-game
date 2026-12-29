//! Real UDP LAN discovery and non-blocking TCP P2P transport for duels & atomic trading.
//!
//! Uses only Rust standard library sockets (std::net::UdpSocket and std::net::TcpListener/TcpStream)
//! so it compiles cleanly and identically on Android (arm64-v8a), Windows (x64), and Linux (x64).

use crate::{
    evaluate_discovered_peer, validate_pairing_hello, DiscoveredPeer, DiscoveryBeacon, NetMessage,
    SessionMode, VersionIdentity, DISCOVERY_UDP_PORT, MATCH_TCP_PORT,
};
use std::collections::{HashMap, VecDeque};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

/// Discovered peer entry tracked by LanDiscovery, including its IP address and freshness timestamp.
#[derive(Debug, Clone)]
pub struct TrackedPeer {
    pub peer: DiscoveredPeer,
    pub host_ip: IpAddr,
    pub last_seen: Instant,
}

/// Non-blocking UDP broadcast listener & announcer for same-network LAN discovery.
pub struct LanDiscovery {
    socket: UdpSocket,
    local_version: VersionIdentity,
    local_device_id: String,
    peers: HashMap<String, TrackedPeer>,
    last_broadcast: Option<Instant>,
    broadcast_port: u16,
}

impl LanDiscovery {
    /// Bind a non-blocking UDP discovery socket. Falls back to an ephemeral port if already in use.
    pub fn bind(
        local_version: VersionIdentity,
        local_device_id: String,
        port: u16,
    ) -> io::Result<Self> {
        let socket = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port))
            .or_else(|_| UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)))?;
        socket.set_nonblocking(true)?;
        let _ = socket.set_broadcast(true);
        Ok(Self {
            socket,
            local_version,
            local_device_id,
            peers: HashMap::new(),
            last_broadcast: None,
            broadcast_port: port,
        })
    }

    pub fn bind_default(
        local_version: VersionIdentity,
        local_device_id: String,
    ) -> io::Result<Self> {
        Self::bind(local_version, local_device_id, DISCOVERY_UDP_PORT)
    }

    /// Broadcast a host DiscoveryBeacon over LAN UDP broadcast (and loopback for local testing).
    pub fn broadcast_if_due(&mut self, display_name: &str, tcp_port: u16, mode: SessionMode) {
        let now = Instant::now();
        if let Some(last) = self.last_broadcast {
            if now.duration_since(last) < Duration::from_secs(1) {
                return;
            }
        }
        self.last_broadcast = Some(now);
        let beacon = DiscoveryBeacon {
            version: self.local_version.clone(),
            host_device_id: self.local_device_id.clone(),
            host_display_name: display_name.to_string(),
            tcp_port,
            mode,
        };
        if let Ok(payload) = serde_json::to_vec(&beacon) {
            let bcast = SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), self.broadcast_port);
            let _ = self.socket.send_to(&payload, bcast);
            let local = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), self.broadcast_port);
            let _ = self.socket.send_to(&payload, local);
        }
    }

    /// Poll incoming UDP beacons and expire peers silent for more than 8 seconds.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let mut buf = [0u8; 4096];
        let now = Instant::now();
        // Keep discovery work bounded even on a busy Wi-Fi network.
        for _ in 0..64 {
            match self.socket.recv_from(&mut buf) {
                Ok((len, src)) => {
                    if let Ok(beacon) = serde_json::from_slice::<DiscoveryBeacon>(&buf[..len]) {
                        if beacon.host_device_id == self.local_device_id {
                            continue;
                        }
                        let evaluated = evaluate_discovered_peer(&self.local_version, beacon);
                        let key = format!("{}@{}", evaluated.beacon.host_device_id, src.ip());
                        changed |= self
                            .peers
                            .get(&key)
                            .is_none_or(|entry| entry.peer != evaluated);
                        self.peers.insert(
                            key,
                            TrackedPeer {
                                peer: evaluated,
                                host_ip: src.ip(),
                                last_seen: now,
                            },
                        );
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        let before = self.peers.len();
        self.peers
            .retain(|_, entry| now.duration_since(entry.last_seen) <= Duration::from_secs(8));
        changed || before != self.peers.len()
    }

    /// Insert a peer directly into the discovery list (used for tests and manual IP entries).
    pub fn insert_discovered(&mut self, beacon: DiscoveryBeacon, host_ip: IpAddr) {
        let evaluated = evaluate_discovered_peer(&self.local_version, beacon);
        let key = format!("{}@{}", evaluated.beacon.host_device_id, host_ip);
        self.peers.insert(
            key,
            TrackedPeer {
                peer: evaluated,
                host_ip,
                last_seen: Instant::now(),
            },
        );
    }

    /// Return all currently visible peers sorted: compatible peers first, then incompatible (greyed out).
    pub fn peers(&self) -> Vec<TrackedPeer> {
        let mut out: Vec<TrackedPeer> = self.peers.values().cloned().collect();
        out.sort_by(|a, b| {
            b.peer.compatible.cmp(&a.peer.compatible).then_with(|| {
                a.peer
                    .beacon
                    .host_display_name
                    .cmp(&b.peer.beacon.host_display_name)
                    .then_with(|| a.host_ip.cmp(&b.host_ip))
                    .then_with(|| {
                        a.peer
                            .beacon
                            .host_device_id
                            .cmp(&b.peer.beacon.host_device_id)
                    })
            })
        });
        out
    }
}

const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
const MAX_MESSAGES_PER_POLL: usize = 32;

/// Framed newline-delimited JSON TCP connection for non-blocking polling in the game loop.
pub struct LanConnection {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    line_buf: Vec<u8>,
    pending: VecDeque<u8>,
    pub peer_addr: SocketAddr,
}

impl LanConnection {
    pub fn from_stream(stream: TcpStream) -> io::Result<Self> {
        let peer_addr = stream.peer_addr()?;
        stream.set_nodelay(true)?;
        stream.set_nonblocking(true)?;
        let reader_stream = stream.try_clone()?;
        reader_stream.set_nonblocking(true)?;
        Ok(Self {
            stream,
            reader: BufReader::new(reader_stream),
            line_buf: Vec::new(),
            pending: VecDeque::new(),
            peer_addr,
        })
    }

    pub fn connect(addr: SocketAddr, timeout: Duration) -> io::Result<Self> {
        let stream = TcpStream::connect_timeout(&addr, timeout)?;
        Self::from_stream(stream)
    }

    pub fn send(&mut self, msg: &NetMessage) -> io::Result<()> {
        let mut frame =
            serde_json::to_vec(msg).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        frame.push(b'\n');
        if frame.len() > MAX_FRAME_BYTES || self.pending.len() + frame.len() > 2 * MAX_FRAME_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "LAN send queue full",
            ));
        }
        self.pending.extend(frame);
        self.flush_pending()
    }

    // A non-blocking write may succeed only partially. Keep the unsent suffix
    // ahead of any subsequent message instead of corrupting the next frame.
    fn flush_pending(&mut self) -> io::Result<()> {
        while !self.pending.is_empty() {
            match self.stream.write(self.pending.as_slices().0) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    self.pending.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Decode only complete frames so split UTF-8 sequences survive partial reads.
    pub fn poll_messages(&mut self) -> io::Result<Vec<NetMessage>> {
        self.flush_pending()?;
        let mut out = Vec::new();
        for _ in 0..MAX_MESSAGES_PER_POLL {
            let remaining = MAX_FRAME_BYTES - self.line_buf.len();
            let mut bounded = std::io::Read::take(&mut self.reader, remaining as u64);
            match bounded.read_until(b'\n', &mut self.line_buf) {
                // Deliver the last frame (e.g. a rejection) before signalling EOF.
                Ok(0) if !out.is_empty() => break,
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "LAN peer disconnected",
                    ))
                }
                Ok(_) if self.line_buf.ends_with(b"\n") => {
                    let msg = serde_json::from_slice(&self.line_buf)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                    out.push(msg);
                    self.line_buf.clear();
                }
                Ok(_) if self.line_buf.len() == MAX_FRAME_BYTES => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "LAN frame too large",
                    ));
                }
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }
}

/// Non-blocking TCP host listener that accepts a guest and enforces the strict version handshake.
pub struct LanHostListener {
    listener: TcpListener,
    pub local_port: u16,
    pub local_version: VersionIdentity,
}

impl LanHostListener {
    pub fn bind(port: u16, local_version: VersionIdentity) -> io::Result<Self> {
        let listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port))?;
        listener.set_nonblocking(true)?;
        let local_port = listener.local_addr()?.port();
        Ok(Self {
            listener,
            local_port,
            local_version,
        })
    }

    pub fn bind_default(local_version: VersionIdentity) -> io::Result<Self> {
        Self::bind(MATCH_TCP_PORT, local_version.clone()).or_else(|_| Self::bind(0, local_version))
    }

    /// Accept a pending guest connection if one is waiting.
    pub fn poll_accept(&self) -> io::Result<Option<LanConnection>> {
        match self.listener.accept() {
            Ok((stream, _)) => Ok(Some(LanConnection::from_stream(stream)?)),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Validate an incoming PairingHello. If mismatched, sends VersionMismatchRejected back.
    pub fn gate_hello(&self, conn: &mut LanConnection, msg: &NetMessage) -> Result<(), String> {
        match validate_pairing_hello(&self.local_version, msg) {
            Ok(()) => Ok(()),
            Err(rej) => {
                let reason = match &rej {
                    NetMessage::VersionMismatchRejected { reason, .. }
                    | NetMessage::ActionRejected { reason, .. } => reason.clone(),
                    _ => "Invalid handshake".to_string(),
                };
                let _ = conn.send(&rej);
                Err(reason)
            }
        }
    }
}

/// Best-effort helper to determine a non-loopback local IPv4 address for display in the LAN Lobby.
pub fn detect_local_ipv4() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("192.0.2.1:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                if !addr.ip().is_loopback() {
                    return addr.ip().to_string();
                }
            }
        }
    }
    "127.0.0.1".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use fcg_core::card::{CardDatabase, Faction};
    use fcg_core::deck::build_starter_deck;
    use fcg_core::state::{Action, GameState, PlayerId};
    use fcg_progression::collection::DeviceCollection;
    use fcg_progression::trade::{TradeLedger, TradeSession};
    use std::thread;

    fn wait_for_messages(conn: &mut LanConnection) -> Vec<NetMessage> {
        for _ in 0..50 {
            if let Ok(msgs) = conn.poll_messages() {
                if !msgs.is_empty() {
                    return msgs;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("Timed out waiting for LAN TCP message");
    }

    #[test]
    fn fragmented_unicode_frame_and_final_message_survive_disconnect() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut sender = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut receiver = LanConnection::from_stream(listener.accept().unwrap().0).unwrap();
        let message = NetMessage::TradeAbort {
            trade_id: "trade".into(),
            reason: "Cancelled — player left".into(),
        };
        let mut wire = serde_json::to_vec(&message).unwrap();
        wire.push(b'\n');
        let split = wire.iter().position(|b| !b.is_ascii()).unwrap() + 1;
        sender.write_all(&wire[..split]).unwrap();
        assert!(receiver.poll_messages().unwrap().is_empty());
        sender.write_all(&wire[split..]).unwrap();
        drop(sender);
        assert_eq!(wait_for_messages(&mut receiver), vec![message]);
    }

    #[test]
    fn tcp_handshake_rejects_mismatched_version_with_reason() {
        let cards_json = include_str!("../../../data/cards.json");
        let host_ver = VersionIdentity::current(cards_json);
        let mut guest_ver = host_ver.clone();
        guest_ver.game_semver = "0.4.0".into();

        let host = LanHostListener::bind(0, host_ver).unwrap();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), host.local_port);

        let mut guest_conn = LanConnection::connect(addr, Duration::from_secs(2)).unwrap();
        let mut host_conn = loop {
            if let Some(c) = host.poll_accept().unwrap() {
                break c;
            }
            thread::sleep(Duration::from_millis(5));
        };

        guest_conn
            .send(&NetMessage::PairingHello {
                version: guest_ver,
                device_id: "guest-1".into(),
                display_name: "Guest".into(),
                public_key_hex: "aa".into(),
            })
            .unwrap();

        let msgs = wait_for_messages(&mut host_conn);
        let err = host.gate_hello(&mut host_conn, &msgs[0]).unwrap_err();
        assert!(err.contains("0.4.0"));
        drop(host_conn);

        let guest_msgs = wait_for_messages(&mut guest_conn);
        assert!(matches!(
            guest_msgs[0],
            NetMessage::VersionMismatchRejected { .. }
        ));
    }

    #[test]
    fn tcp_head_to_head_match_and_atomic_trade_roundtrip() {
        let cards_json = include_str!("../../../data/cards.json");
        let db = CardDatabase::from_json(cards_json).unwrap();
        let ver = VersionIdentity::current(cards_json);

        let host = LanHostListener::bind(0, ver.clone()).unwrap();
        let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), host.local_port);

        let mut guest_conn = LanConnection::connect(addr, Duration::from_secs(2)).unwrap();
        let mut host_conn = loop {
            if let Some(c) = host.poll_accept().unwrap() {
                break c;
            }
            thread::sleep(Duration::from_millis(5));
        };

        guest_conn
            .send(&NetMessage::PairingHello {
                version: ver,
                device_id: "guest-2".into(),
                display_name: "Guest".into(),
                public_key_hex: "bb".into(),
            })
            .unwrap();
        let hello = wait_for_messages(&mut host_conn);
        assert!(host.gate_hello(&mut host_conn, &hello[0]).is_ok());

        let d0 = build_starter_deck(&db, Faction::Verdant);
        let d1 = build_starter_deck(&db, Faction::Ember);
        let mut state = GameState::new(&db, d0, d1, 1337).unwrap();
        host_conn
            .send(&NetMessage::StateUpdate {
                view: Box::new(crate::PlayerView::from_state(&state, PlayerId::P1)),
            })
            .unwrap();
        let sync = wait_for_messages(&mut guest_conn);
        assert!(matches!(sync[0], NetMessage::StateUpdate { .. }));

        guest_conn
            .send(&NetMessage::SubmitAction {
                expected_seq: state.log.len() as u64,
                action: Action::PassPriority,
            })
            .unwrap();
        let act_msgs = wait_for_messages(&mut host_conn);
        if let NetMessage::SubmitAction { action, .. } = &act_msgs[0] {
            state.apply_action(&db, action.clone()).unwrap();
        } else {
            panic!("Expected SubmitAction");
        }

        let mut col_host = DeviceCollection::new("host-dev");
        let mut col_guest = DeviceCollection::new("guest-dev");
        let c_h = col_host.mint_card(&db, "base-01", "0001").unwrap();
        let c_g = col_guest.mint_card(&db, "base-01", "0002").unwrap();

        guest_conn
            .send(&NetMessage::TradeOfferUpdate {
                trade_id: "t-lan-1".into(),
                offered_cards: vec![c_g.clone()],
            })
            .unwrap();
        let offer_msgs = wait_for_messages(&mut host_conn);
        let guest_offer = match &offer_msgs[0] {
            NetMessage::TradeOfferUpdate { offered_cards, .. } => offered_cards.clone(),
            _ => panic!("Expected TradeOfferUpdate"),
        };

        let mut session = TradeSession::new("t-lan-1");
        session.set_offer_a(vec![c_h.serial.clone()]).unwrap();
        session
            .set_offer_b(vec![guest_offer[0].serial.clone()])
            .unwrap();
        session.lock(true);
        session.lock(false);
        session.confirm(true).unwrap();
        session.confirm(false).unwrap();
        let mut led_a = TradeLedger::default();
        let mut led_b = TradeLedger::default();
        session
            .commit_atomic(
                &db,
                &mut col_host,
                &mut col_guest,
                &mut led_a,
                &mut led_b,
                1735430001,
            )
            .unwrap();

        assert_eq!(col_host.owned_count("0002"), 1);
        assert_eq!(col_guest.owned_count("0001"), 1);
        assert_eq!(col_host.minted_count("base-01", "0001"), 1);
        assert_eq!(col_host.minted_count("base-01", "0002"), 0);
    }
}
