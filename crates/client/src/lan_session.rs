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
use fcg_progression::collection::{CardInstance, TransferRecord};
use fcg_progression::trade::MAX_CARDS_PER_SIDE;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq)]
pub enum LanEvent {
    PeersChanged,
    Connected { peer_name: String, is_host: bool },
    VersionRejected { reason: String },
    DuelInvited,
    MatchStartedHost { guest_deck: Vec<String> },
    GuestViewUpdated(Box<PlayerView>),
    GuestActionReceived { expected_seq: u64, action: Action },
    ActionRejected(String),
    Trade(NetMessage),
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
    pub duel_invited: bool,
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
            duel_invited: false,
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
        conn.send(&self.hello(profile))
            .map_err(|e| format!("Handshake send failed: {}", e))?;
        self.connection = Some(conn);
        self.is_host = false;
        self.handshake_ok = false;
        Ok(())
    }

    fn hello(&self, profile: &PlayerProfile) -> NetMessage {
        NetMessage::PairingHello {
            version: self.local_version.clone(),
            device_id: profile.device_id.clone(),
            display_name: profile.display_name.clone(),
            public_key_hex: String::new(),
        }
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
        self.duel_invited = false;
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
            if disc.poll() && self.connection.is_none() {
                events.push(LanEvent::PeersChanged);
            }
        }

        if self.is_host && self.connection.is_none() {
            if let Some(listener) = &self.host_listener {
                if let Ok(Some(conn)) = listener.poll_accept() {
                    self.connection = Some(conn);
                }
            }
        }

        let Some(conn) = &mut self.connection else {
            return events;
        };
        let msgs = match conn.poll_messages() {
            Ok(msgs) => msgs,
            Err(e) => {
                self.disconnect();
                return vec![LanEvent::Disconnected {
                    reason: e.to_string(),
                }];
            }
        };

        for msg in msgs {
            if !self.handshake_ok {
                let NetMessage::PairingHello {
                    ref version,
                    ref device_id,
                    ref display_name,
                    ..
                } = msg
                else {
                    self.disconnect();
                    events.push(match msg {
                        NetMessage::VersionMismatchRejected { reason, .. } => {
                            LanEvent::VersionRejected { reason }
                        }
                        _ => LanEvent::Disconnected {
                            reason: "Expected LAN version handshake".into(),
                        },
                    });
                    break;
                };
                if let Err(mismatch) = fcg_net::verify_peer_version(&self.local_version, version) {
                    if self.is_host {
                        let mut remote = mismatch.clone();
                        std::mem::swap(&mut remote.local, &mut remote.remote);
                        let _ = self.send(&NetMessage::VersionMismatchRejected {
                            host_version: self.local_version.clone(),
                            guest_version: version.clone(),
                            reason: remote.user_message(),
                        });
                    }
                    self.disconnect();
                    events.push(LanEvent::VersionRejected {
                        reason: mismatch.user_message(),
                    });
                    break;
                }
                if self.is_host {
                    if let Err(reason) = self.send(&self.hello(profile)) {
                        self.disconnect();
                        events.push(LanEvent::Disconnected { reason });
                        break;
                    }
                }
                self.handshake_ok = true;
                self.peer_name = Some(display_name.clone());
                self.peer_device_id = Some(device_id.clone());
                events.push(LanEvent::Connected {
                    peer_name: display_name.clone(),
                    is_host: self.is_host,
                });
                continue;
            }

            match msg {
                NetMessage::DuelInvite if !self.is_host => events.push(LanEvent::DuelInvited),
                NetMessage::DeckReveal { deck_card_ids, .. }
                    if self.is_host && self.duel_invited =>
                {
                    self.duel_invited = false;
                    events.push(LanEvent::MatchStartedHost {
                        guest_deck: deck_card_ids,
                    });
                }
                NetMessage::StateUpdate { view }
                    if !self.is_host && view.viewer == PlayerId::P1 =>
                {
                    events.push(LanEvent::GuestViewUpdated(view));
                }
                NetMessage::SubmitAction {
                    expected_seq,
                    action,
                } if self.is_host => {
                    events.push(LanEvent::GuestActionReceived {
                        expected_seq,
                        action,
                    });
                }
                NetMessage::ActionRejected { reason, .. } if !self.is_host => {
                    events.push(LanEvent::ActionRejected(reason));
                }
                NetMessage::TradeOpened { .. } | NetMessage::TradeCommit { .. }
                    if !self.is_host =>
                {
                    events.push(LanEvent::Trade(msg));
                }
                NetMessage::TradeOfferUpdate { .. }
                | NetMessage::TradeLock { .. }
                | NetMessage::TradePrepare { .. }
                | NetMessage::TradeStatusRequest { .. }
                | NetMessage::TradeStatus { .. }
                | NetMessage::TradeAbort { .. } => {
                    events.push(LanEvent::Trade(msg));
                }
                _ => {}
            }
        }
        events
    }
}

/// A guest must save this record before sending a prepare. While the outcome is
/// unknown we cannot spend the same cards in another trade. The host records its
/// decision in the same profile write as its collection before sending commit.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PendingLanTrade {
    pub trade_id: String,
    pub host_id: String,
    pub sent: Vec<String>,
    pub received: Vec<CardInstance>,
}

pub fn persist_pending_trade(
    profile: &mut PlayerProfile,
    pending: Option<PendingLanTrade>,
) -> Result<(), String> {
    let old = std::mem::replace(&mut profile.pending_lan_trade, pending);
    if let Err(e) = profile.save_default() {
        profile.pending_lan_trade = old;
        return Err(format!("Could not save trade preparation. {e}"));
    }
    Ok(())
}

/// Validate the entire exchange on a copy before indicating readiness to our peer.
/// The live profile is untouched even if the last incoming card fails validation.
pub fn prepare_local_trade(
    db: &CardDatabase,
    profile: &PlayerProfile,
    trade_id: &str,
    my_offer_serials: &[String],
    peer_offer_cards: &[CardInstance],
    peer_device_id: &str,
) -> Result<PlayerProfile, String> {
    if my_offer_serials.is_empty() && peer_offer_cards.is_empty() {
        return Err("Choose at least one card to trade.".into());
    }
    if my_offer_serials.len() > MAX_CARDS_PER_SIDE || peer_offer_cards.len() > MAX_CARDS_PER_SIDE {
        return Err("A trade can include at most ten cards per player.".into());
    }
    if trade_id.is_empty()
        || profile
            .trade_ledger
            .entries
            .iter()
            .any(|e| e.trade_id == trade_id)
    {
        return Err("Invalid or already completed trade.".into());
    }
    if peer_device_id.is_empty() || peer_device_id == profile.device_id {
        return Err("Trading requires two different player profiles.".into());
    }

    if let Some(pending) = &profile.pending_lan_trade {
        if pending.trade_id != trade_id
            || pending.host_id != peer_device_id
            || pending.sent != my_offer_serials
            || pending.received != peer_offer_cards
        {
            return Err(
                "Reconnect to your previous trading partner to finish a pending trade.".into(),
            );
        }
    }
    let mut staged = profile.clone();
    staged.pending_lan_trade = None;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for serial in my_offer_serials {
        staged
            .collection
            .remove_for_trade(serial)
            .map_err(|e| e.to_string())?;
    }
    let mut received = Vec::new();
    for offered in peer_offer_cards {
        if offered.serial.is_empty() || my_offer_serials.contains(&offered.serial) {
            return Err("A card cannot be on both sides of a trade.".into());
        }
        let mut incoming = offered.clone();
        incoming.transfer_history.push(TransferRecord {
            trade_id: trade_id.into(),
            from_device: peer_device_id.into(),
            to_device: profile.device_id.clone(),
            timestamp_secs: now,
            signature: String::new(),
        });
        received.push(incoming.serial.clone());
        staged
            .collection
            .receive_from_trade(db, incoming)
            .map_err(|e| e.to_string())?;
    }

    // Remove only deck copies that no longer have a corresponding owned card.
    let mut kept = std::collections::HashMap::new();
    staged.active_deck.retain(|id| {
        if db.get(id).is_some_and(|card| card.is_basic_land()) {
            return true;
        }
        let remaining = kept
            .entry(id.clone())
            .or_insert_with(|| staged.collection.owned_count(id));
        if *remaining == 0 {
            return false;
        }
        *remaining -= 1;
        true
    });
    staged.trade_ledger.append(
        trade_id,
        now,
        &profile.device_id,
        peer_device_id,
        my_offer_serials.to_vec(),
        received,
    );
    Ok(staged)
}

/// Save the entire staged profile before replacing the live one.
pub fn apply_local_trade_commit(
    db: &CardDatabase,
    profile: &mut PlayerProfile,
    trade_id: &str,
    my_offer_serials: &[String],
    peer_offer_cards: &[CardInstance],
    peer_device_id: &str,
) -> Result<(usize, usize), String> {
    let staged = prepare_local_trade(
        db,
        profile,
        trade_id,
        my_offer_serials,
        peer_offer_cards,
        peer_device_id,
    )?;
    staged
        .save_default()
        .map_err(|e| format!("Could not save trade: {e}"))?;
    *profile = staged;
    Ok((peer_offer_cards.len(), my_offer_serials.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::BASE_SET_ID;

    #[test]
    fn invalid_trade_cannot_partially_remove_owned_cards() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let mut player = PlayerProfile::new_fresh_install(&db, 1);
        let peer = PlayerProfile::new_fresh_install(&db, 2);
        let original = player.clone();
        let serial = player.collection.owned[0].serial.clone();
        let incoming = peer.collection.owned[0].clone();
        let mut invalid = incoming.clone();
        invalid.serial.push_str("-x");
        invalid.card_id = "unknown".into();

        for (outgoing, incoming) in [
            (vec![serial.clone(), serial.clone()], vec![]),
            (
                vec![serial.clone()],
                vec![incoming.clone(), incoming.clone()],
            ),
            (vec![serial.clone()], vec![incoming.clone(), invalid]),
            (
                vec![serial.clone()],
                vec![original.collection.owned[0].clone()],
            ),
            (vec![], vec![incoming; MAX_CARDS_PER_SIDE + 1]),
        ] {
            assert!(apply_local_trade_commit(
                &db,
                &mut player,
                "bad",
                &outgoing,
                &incoming,
                &peer.device_id
            )
            .is_err());
            assert_eq!(player.collection, original.collection);
            assert_eq!(player.active_deck, original.active_deck);
            assert_eq!(player.trade_ledger, original.trade_ledger);
        }
    }

    #[test]
    fn gifts_preserve_mint_counts_remove_unowned_deck_copies_and_cannot_replay() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let mut player = PlayerProfile::new_fresh_install(&db, 1);
        let mut peer = PlayerProfile::new_fresh_install(&db, 2);
        let card = player
            .collection
            .owned
            .iter()
            .find(|c| !db.get(&c.card_id).unwrap().is_basic_land())
            .unwrap()
            .clone();
        let before = player.collection.minted_count(BASE_SET_ID, &card.card_id);
        let peer_before = peer.collection.minted_count(BASE_SET_ID, &card.card_id);
        let sent = std::slice::from_ref(&card.serial);
        let recv = std::slice::from_ref(&card);
        assert_eq!(
            apply_local_trade_commit(&db, &mut player, "gift", sent, &[], &peer.device_id),
            Ok((0, 1))
        );
        assert_eq!(
            apply_local_trade_commit(&db, &mut peer, "gift", &[], recv, &player.device_id),
            Ok((1, 0))
        );
        assert_eq!(
            player.collection.minted_count(BASE_SET_ID, &card.card_id),
            before
        );
        assert_eq!(
            peer.collection.minted_count(BASE_SET_ID, &card.card_id),
            peer_before
        );
        assert_eq!(player.active_deck.len(), 39);
        assert!(peer.trade_ledger.verify_chain());
        assert_eq!(
            peer.collection.owned.last().unwrap().transfer_history[0].from_device,
            player.device_id
        );
        let second = player.collection.owned[0].serial.clone();
        assert!(apply_local_trade_commit(
            &db,
            &mut player,
            "gift",
            &[second],
            &[],
            &peer.device_id
        )
        .is_err());
        assert_eq!(player.trade_ledger.entries.len(), 1);
    }
}
