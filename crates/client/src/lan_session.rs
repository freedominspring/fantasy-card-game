//! Live LAN Multiplayer & Atomic Trade session controller for the Bevy client.
//!
//! Coordinates UDP same-network discovery, TCP host/guest pairing with strict
//! VersionIdentity handshake, host-authoritative head-to-head matches, and
//! two-phase atomic trading with ownership & per-device supply cap enforcement.

use crate::profile::PlayerProfile;
use fcg_core::card::CardDatabase;
use fcg_core::state::{Action, GameState, PlayerId};
use fcg_net::transport::{
    detect_local_ipv4, LanConnection, LanDiscovery, LanHostListener, TrackedPeer,
};
use fcg_net::{NetMessage, PlayerView, SessionMode, VersionIdentity, MATCH_TCP_PORT};
use fcg_progression::collection::CardInstance;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LanEvent {
    Connected { peer_name: String, is_host: bool },
    VersionRejected { reason: String },
    MatchStartedHost { guest_deck: Vec<String> },
    GuestViewUpdated(Box<PlayerView>),
    GuestActionReceived(Action),
    TradeOfferReceived(Vec<CardInstance>),
    TradePeerLocked,
    TradePeerConfirmed,
    TradeCommitted { received: usize, sent: usize },
    TradeAborted { reason: String },
    Disconnected { reason: String },
}

pub struct LanRuntime {
    pub local_version: VersionIdentity,
    pub local_ip: String,
    pub discovery: Option<LanDiscovery>,
    pub host_listener: Option<LanHostListener>,
    pub connection: Option<LanConnection>,
    pub is_host: bool,
    pub handshake_ok: bool,
    pub peer_name: Option<String>,
    pub peer_device_id: Option<String>,
    pub guest_view: Option<PlayerView>,
}

impl LanRuntime {
    pub fn new(cards_json: &str, device_id: &str) -> Self {
        let local_version = VersionIdentity::current(cards_json);
        let discovery =
            LanDiscovery::bind_default(local_version.clone(), device_id.to_string()).ok();
        Self {
            local_version,
            local_ip: detect_local_ipv4(),
            discovery,
            host_listener: None,
            connection: None,
            is_host: false,
            handshake_ok: false,
            peer_name: None,
            peer_device_id: None,
            guest_view: None,
        }
    }

    pub fn start_hosting(&mut self) -> Result<u16, String> {
        self.disconnect();
        let listener = LanHostListener::bind_default(self.local_version.clone())
            .map_err(|e| format!("Failed to bind LAN host socket: {}", e))?;
        let port = listener.local_port;
        self.host_listener = Some(listener);
        self.is_host = true;
        Ok(port)
    }

    pub fn join_ip(
        &mut self,
        ip_str: &str,
        port: u16,
        profile: &PlayerProfile,
    ) -> Result<(), String> {
        self.disconnect();
        let ip: IpAddr = ip_str
            .trim()
            .parse()
            .map_err(|_| format!("Invalid IP address: {}", ip_str))?;
        let addr = SocketAddr::new(ip, port);
        let mut conn = LanConnection::connect(addr, Duration::from_secs(3))
            .map_err(|e| format!("Could not connect to {}: {}", addr, e))?;
        conn.send(&NetMessage::PairingHello {
            version: self.local_version.clone(),
            device_id: profile.device_id.clone(),
            display_name: profile.display_name.clone(),
            public_key_hex: "lan-local".to_string(),
        })
        .map_err(|e| format!("Handshake send failed: {}", e))?;
        self.connection = Some(conn);
        self.is_host = false;
        self.handshake_ok = false;
        Ok(())
    }

    pub fn join_peer(&mut self, peer: &TrackedPeer, profile: &PlayerProfile) -> Result<(), String> {
        if !peer.peer.compatible {
            return Err(peer
                .peer
                .mismatch_reason
                .clone()
                .unwrap_or_else(|| "Incompatible version".to_string()));
        }
        self.join_ip(
            &peer.host_ip.to_string(),
            peer.peer.beacon.tcp_port,
            profile,
        )
    }

    pub fn disconnect(&mut self) {
        self.host_listener = None;
        self.connection = None;
        self.is_host = false;
        self.handshake_ok = false;
        self.peer_name = None;
        self.peer_device_id = None;
        self.guest_view = None;
    }

    pub fn discovered_peers(&self) -> Vec<TrackedPeer> {
        self.discovery
            .as_ref()
            .map(|d| d.peers())
            .unwrap_or_default()
    }

    pub fn send(&mut self, msg: &NetMessage) -> Result<(), String> {
        if let Some(conn) = &mut self.connection {
            conn.send(msg).map_err(|e| format!("LAN send error: {}", e))
        } else {
            Err("Not connected to a LAN peer".to_string())
        }
    }

    pub fn sync_host_state(&mut self, db: &CardDatabase, state: &GameState) {
        if self.is_host && self.handshake_ok {
            let view = PlayerView::from_state_with_actions(db, state, PlayerId::P1);
            let _ = self.send(&NetMessage::StateUpdate {
                view: Box::new(view),
            });
        }
    }

    /// Poll UDP discovery & TCP socket without blocking Bevy's frame loop.
    pub fn poll(&mut self, profile: &PlayerProfile, mode: SessionMode) -> Vec<LanEvent> {
        let mut events = Vec::new();
        if let Some(disc) = &mut self.discovery {
            if self.is_host && self.connection.is_none() {
                let port = self
                    .host_listener
                    .as_ref()
                    .map(|l| l.local_port)
                    .unwrap_or(MATCH_TCP_PORT);
                disc.broadcast_if_due(&profile.display_name, port, mode);
            }
            disc.poll();
        }

        if self.is_host && self.connection.is_none() {
            if let Some(listener) = &self.host_listener {
                if let Ok(Some(conn)) = listener.poll_accept() {
                    self.connection = Some(conn);
                }
            }
        }

        let polled = if let Some(conn) = &mut self.connection {
            match conn.poll_messages() {
                Ok(msgs) => Ok(msgs),
                Err(e) => Err(e.to_string()),
            }
        } else {
            return events;
        };

        match polled {
            Err(reason) => {
                self.connection = None;
                self.handshake_ok = false;
                events.push(LanEvent::Disconnected { reason });
            }
            Ok(msgs) => {
                for msg in msgs {
                    match msg {
                        NetMessage::PairingHello {
                            ref device_id,
                            ref display_name,
                            ..
                        } if self.is_host => {
                            let gate = if let (Some(listener), Some(conn)) =
                                (&self.host_listener, &mut self.connection)
                            {
                                listener.gate_hello(conn, &msg)
                            } else {
                                Err("Host listener inactive".into())
                            };
                            match gate {
                                Ok(()) => {
                                    self.handshake_ok = true;
                                    self.peer_name = Some(display_name.clone());
                                    self.peer_device_id = Some(device_id.clone());
                                    let _ = self.send(&NetMessage::PairingConfirm {
                                        six_digit_code: "000000".into(),
                                    });
                                    events.push(LanEvent::Connected {
                                        peer_name: display_name.clone(),
                                        is_host: true,
                                    });
                                }
                                Err(reason) => {
                                    self.connection = None;
                                    self.handshake_ok = false;
                                    events.push(LanEvent::VersionRejected { reason });
                                }
                            }
                        }
                        NetMessage::PairingConfirm { .. } if !self.is_host => {
                            self.handshake_ok = true;
                            self.peer_name = Some("LAN Host".into());
                            // Immediately reveal our active deck so host can start a duel if requested
                            let _ = self.send(&NetMessage::DeckReveal {
                                deck_card_ids: profile.active_deck.clone(),
                                shuffle_nonce: format!("lan-{}", profile.first_install_seed),
                            });
                            events.push(LanEvent::Connected {
                                peer_name: "LAN Host".into(),
                                is_host: false,
                            });
                        }
                        NetMessage::VersionMismatchRejected { reason, .. } => {
                            self.connection = None;
                            self.handshake_ok = false;
                            events.push(LanEvent::VersionRejected { reason });
                        }
                        NetMessage::DeckReveal { deck_card_ids, .. } if self.is_host => {
                            events.push(LanEvent::MatchStartedHost {
                                guest_deck: deck_card_ids,
                            });
                        }
                        NetMessage::StateUpdate { view } => {
                            self.guest_view = Some((*view).clone());
                            events.push(LanEvent::GuestViewUpdated(view));
                        }
                        NetMessage::SubmitAction { action, .. } if self.is_host => {
                            events.push(LanEvent::GuestActionReceived(action));
                        }
                        NetMessage::TradeOfferUpdate { offered_cards, .. } => {
                            events.push(LanEvent::TradeOfferReceived(offered_cards));
                        }
                        NetMessage::TradeLock { .. } => events.push(LanEvent::TradePeerLocked),
                        NetMessage::TradeConfirm { .. } => {
                            events.push(LanEvent::TradePeerConfirmed)
                        }
                        NetMessage::TradeCommit { .. } => {
                            events.push(LanEvent::TradeCommitted {
                                received: 0,
                                sent: 0,
                            });
                        }
                        NetMessage::TradeAbort { reason, .. } => {
                            events.push(LanEvent::TradeAborted { reason });
                        }
                        _ => {}
                    }
                }
            }
        }
        events
    }
}

/// Execute our local half of a confirmed atomic LAN trade, enforcing ownership and
/// rejecting duplicate serials while NEVER refunding or bypassing per-device supply caps.
pub fn apply_local_trade_commit(
    db: &CardDatabase,
    profile: &mut PlayerProfile,
    trade_id: &str,
    my_offer_serials: &[String],
    peer_offer_cards: &[CardInstance],
    peer_device_id: &str,
) -> Result<(usize, usize), String> {
    // 1. Validate we own every serial we offered
    for serial in my_offer_serials {
        if !profile.collection.owned.iter().any(|c| &c.serial == serial) {
            return Err(format!(
                "Trade aborted: you no longer own serial {}",
                serial
            ));
        }
    }
    // 2. Validate incoming serials are not duplicates in our collection
    for incoming in peer_offer_cards {
        if profile
            .collection
            .owned
            .iter()
            .any(|c| c.serial == incoming.serial)
        {
            return Err(format!(
                "Trade aborted: duplicate serial {}",
                incoming.serial
            ));
        }
    }

    // 3. Remove our offered instances (minted_count is NEVER decremented — supply cap preserved!)
    let mut sent_serials = Vec::with_capacity(my_offer_serials.len());
    for serial in my_offer_serials {
        let inst = profile
            .collection
            .remove_for_trade(serial)
            .map_err(|e| format!("{:?}", e))?;
        sent_serials.push(inst.serial);
    }

    // 4. Receive peer's instances (does NOT consume our mint cap; traded cards are owned outside mint cap)
    let mut recv_serials = Vec::with_capacity(peer_offer_cards.len());
    for incoming in peer_offer_cards {
        profile
            .collection
            .receive_from_trade(db, incoming.clone())
            .map_err(|e| format!("{:?}", e))?;
        recv_serials.push(incoming.serial.clone());
    }

    // 5. Append to hash-chained TradeLedger
    let now_ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let received_len = recv_serials.len();
    let sent_len = sent_serials.len();
    profile.trade_ledger.append(
        trade_id,
        now_ts,
        &profile.device_id,
        peer_device_id,
        sent_serials,
        recv_serials,
    );
    let _ = profile.save_default();
    Ok((received_len, sent_len))
}
