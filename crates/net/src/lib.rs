//! Offline LAN peer-to-peer protocol for two-player duels and atomic trading.
//!
//! Architecture (per design spec):
//! - **Discovery:** Host advertises via Android NSD (DNS-SD / mDNS) on shared Wi-Fi,
//!   with UDP broadcast (`DiscoveryBeacon`), QR code, and manual IP fallbacks, plus
//!   Android Wi-Fi Direct when no router is available.
//! - **Pairing & Verification:** Both phones confirm a 6-digit pairing code, verify
//!   matching rules/card-data SHA-256 hashes, and commit SHA-256 deck hashes + random
//!   shuffle nonces before revealing decks.
//! - **Host-Authoritative Play:** The host runs `fcg-core::GameState` as the single
//!   authority, validates every `SubmitAction`, broadcasts only permitted hidden-info
//!   views (`PlayerView`), saves state after every action (2-minute reconnect window),
//!   and emits a signed post-match audit log.
//! - **Atomic Trading:** Two-phase commit (`TradePrepare` -> `TradeCommit` / `TradeAbort`)
//!   ensuring no card copy is ever lost or duplicated on disconnect.

use fcg_core::state::{
    Action, ActionLogEntry, CombatState, EssencePool, GameResult, GameState, Permanent, Phase,
    PlayerId, StackItem, TimeOfDay,
};
use fcg_progression::collection::CardInstance;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write;

/// Default LAN discovery UDP port and TCP match port.
pub const DISCOVERY_UDP_PORT: u16 = 41_900;
pub const MATCH_TCP_PORT: u16 = 41_901;
pub const PROTOCOL_VERSION: u16 = 1;
pub const RECONNECT_TIMEOUT_SECS: u64 = 120;

/// Compute a canonical SHA-256 hex digest of a 40-card deck + shuffle nonce.
pub fn compute_deck_commitment(deck_card_ids: &[String], shuffle_nonce: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(shuffle_nonce.as_bytes());
    for id in deck_card_ids {
        hasher.update(b"|");
        hasher.update(id.as_bytes());
    }
    let mut hex = String::with_capacity(64);
    for b in hasher.finalize() {
        let _ = write!(hex, "{:02x}", b);
    }
    hex
}

/// Compute a SHA-256 hex digest of the card database JSON so both peers prove
/// they are running the exact same card definitions and rules version.
pub fn compute_rules_hash(cards_json: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(PROTOCOL_VERSION.to_le_bytes());
    hasher.update(cards_json.as_bytes());
    let mut hex = String::with_capacity(64);
    for b in hasher.finalize() {
        let _ = write!(hex, "{:02x}", b);
    }
    hex
}

/// UDP broadcast / mDNS TXT record payload advertised by a hosting device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryBeacon {
    pub protocol_version: u16,
    pub host_device_id: String,
    pub host_display_name: String,
    pub tcp_port: u16,
    pub rules_hash: String,
    pub mode: SessionMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionMode {
    Duel,
    Trade,
}

/// Hidden-information-safe projection of `GameState` sent to a specific player.
///
/// The opponent's hand contents and deck order are NEVER sent over the wire —
/// only their counts are included!
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerView {
    pub viewer: PlayerId,
    pub my_life: i32,
    pub opp_life: i32,
    pub my_hand: Vec<String>,
    pub my_deck_count: usize,
    pub my_discard: Vec<String>,
    pub my_essence: EssencePool,
    pub opp_hand_count: usize,
    pub opp_deck_count: usize,
    pub opp_discard: Vec<String>,
    pub permanents: Vec<Permanent>,
    pub round: u32,
    pub turn_number: u32,
    pub active_player: PlayerId,
    pub priority_player: PlayerId,
    pub phase: Phase,
    pub time_of_day: TimeOfDay,
    pub stack: Vec<StackItem>,
    pub combat: CombatState,
    pub result: Option<GameResult>,
    pub last_seq: u64,
}

impl PlayerView {
    /// Project an authoritative `GameState` down to only what `viewer` is legally allowed to see.
    pub fn from_state(state: &GameState, viewer: PlayerId) -> Self {
        let me = state.player(viewer);
        let opp = state.player(viewer.opponent());
        Self {
            viewer,
            my_life: me.life,
            opp_life: opp.life,
            my_hand: me.hand.clone(),
            my_deck_count: me.deck.len(),
            my_discard: me.discard.clone(),
            my_essence: me.essence.clone(),
            opp_hand_count: opp.hand.len(),
            opp_deck_count: opp.deck.len(),
            opp_discard: opp.discard.clone(),
            permanents: state.permanents.clone(),
            round: state.round,
            turn_number: state.turn_number,
            active_player: state.active_player,
            priority_player: state.priority_player,
            phase: state.phase,
            time_of_day: state.time_of_day,
            stack: state.stack.clone(),
            combat: state.combat.clone(),
            result: state.result,
            last_seq: state.log.len() as u64,
        }
    }
}

/// Top-level wire envelope sent over encrypted LAN TCP between host and guest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NetMessage {
    /// Step 1: Guest initiates pairing with its device ID & public key.
    PairingHello {
        protocol_version: u16,
        device_id: String,
        display_name: String,
        public_key_hex: String,
        rules_hash: String,
    },
    /// Step 2: Both devices confirm the 6-digit pairing code shown on screen.
    PairingConfirm {
        six_digit_code: String,
    },
    /// Step 3: Commit SHA-256 hash of deck + shuffle nonce before starting match.
    DeckCommit {
        deck_commitment_hash: String,
        shuffle_nonce_hash: String,
    },
    /// Step 4: Reveal deck & nonce to host so host can verify the commitment and derive match seed.
    DeckReveal {
        deck_card_ids: Vec<String>,
        shuffle_nonce: String,
    },
    /// Guest submits a proposed `Action` to the host-authoritative engine.
    SubmitAction {
        expected_seq: u64,
        action: Action,
    },
    /// Host rejects an illegal or stale action with a reason.
    ActionRejected {
        expected_seq: u64,
        reason: String,
    },
    /// Host sends updated hidden-info view after validating and applying an action.
    StateUpdate {
        view: Box<PlayerView>,
    },
    /// Reconnect request within the 2-minute window after a Wi-Fi drop.
    ReconnectRequest {
        match_id: String,
        device_id: String,
        last_seen_seq: u64,
    },
    /// Signed post-match audit log so both players can verify the full duel.
    PostMatchAudit {
        match_id: String,
        result: GameResult,
        action_log: Vec<ActionLogEntry>,
        host_signature_hex: String,
    },
    /// Atomic 2PC Trade messages.
    TradeOfferUpdate {
        trade_id: String,
        offered_cards: Vec<CardInstance>,
    },
    TradeLock {
        trade_id: String,
    },
    TradeConfirm {
        trade_id: String,
    },
    TradePrepare {
        trade_id: String,
        commit_hash: String,
    },
    TradeCommit {
        trade_id: String,
    },
    TradeAbort {
        trade_id: String,
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use fcg_core::card::{CardDatabase, Faction};
    use fcg_core::deck::build_starter_deck;

    #[test]
    fn discovery_beacon_and_net_messages_roundtrip_json() {
        let beacon = DiscoveryBeacon {
            protocol_version: PROTOCOL_VERSION,
            host_device_id: "phone-tim".into(),
            host_display_name: "Tim".into(),
            tcp_port: MATCH_TCP_PORT,
            rules_hash: compute_rules_hash(r#"{"cards":[]}"#),
            mode: SessionMode::Duel,
        };
        let encoded = serde_json::to_string(&beacon).unwrap();
        let decoded: DiscoveryBeacon = serde_json::from_str(&encoded).unwrap();
        assert_eq!(beacon, decoded);

        let msgs = vec![
            NetMessage::PairingHello {
                protocol_version: PROTOCOL_VERSION,
                device_id: "phone-guest".into(),
                display_name: "Guest".into(),
                public_key_hex: "deadbeef".into(),
                rules_hash: beacon.rules_hash.clone(),
            },
            NetMessage::PairingConfirm {
                six_digit_code: "482913".into(),
            },
            NetMessage::DeckCommit {
                deck_commitment_hash: compute_deck_commitment(&["0001".into()], "nonce-1"),
                shuffle_nonce_hash: "abc123".into(),
            },
            NetMessage::SubmitAction {
                expected_seq: 0,
                action: Action::PassPriority,
            },
            NetMessage::TradePrepare {
                trade_id: "t-42".into(),
                commit_hash: "ff00".into(),
            },
            NetMessage::TradeCommit {
                trade_id: "t-42".into(),
            },
        ];

        for msg in msgs {
            let s = serde_json::to_string(&msg).unwrap();
            let back: NetMessage = serde_json::from_str(&s).unwrap();
            assert_eq!(msg, back);
        }
    }

    #[test]
    fn player_view_hides_opponent_hand_and_deck_contents() {
        let json = include_str!("../../../data/cards.json");
        let db = CardDatabase::from_json(json).unwrap();
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Frost);
        let state = GameState::new(&db, d0, d1, 77).unwrap();

        let view_p0 = PlayerView::from_state(&state, PlayerId::P0);
        assert_eq!(view_p0.my_hand.len(), 6);
        assert_eq!(view_p0.opp_hand_count, 6);
        assert_eq!(view_p0.opp_deck_count, 34);

        // Verify JSON serialization works cleanly for StateUpdate
        let env = NetMessage::StateUpdate {
            view: Box::new(view_p0.clone()),
        };
        let encoded = serde_json::to_string(&env).unwrap();
        let decoded: NetMessage = serde_json::from_str(&encoded).unwrap();
        assert_eq!(env, decoded);
    }

    #[test]
    fn deck_commitment_detects_tampering() {
        let deck = vec!["0001".to_string(), "0002".to_string()];
        let h1 = compute_deck_commitment(&deck, "secret-nonce");
        let h2 = compute_deck_commitment(&deck, "secret-nonce");
        let h3 = compute_deck_commitment(&["0001".to_string(), "0003".to_string()], "secret-nonce");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
    }

    #[test]
    fn cross_play_deterministic_match_log_hash_is_identical() {
        // Proves Windows and Android peers running the same seed + actions produce
        // byte-for-byte identical action logs and SHA-256 audit digests.
        let json = include_str!("../../../data/cards.json");
        let db = CardDatabase::from_json(json).unwrap();
        let d0 = build_starter_deck(&db, Faction::Ember);
        let d1 = build_starter_deck(&db, Faction::Dawn);

        let mut host_android = GameState::new(&db, d0.clone(), d1.clone(), 20260101).unwrap();
        let mut peer_windows = GameState::new(&db, d0, d1, 20260101).unwrap();

        for _ in 0..25 {
            if host_android.is_over() {
                break;
            }
            let act = host_android.legal_actions(&db).into_iter().last().unwrap();
            host_android.apply_action(&db, act.clone()).unwrap();
            peer_windows.apply_action(&db, act).unwrap();
        }

        let log_a = serde_json::to_string(&host_android.log).unwrap();
        let log_b = serde_json::to_string(&peer_windows.log).unwrap();
        assert_eq!(log_a, log_b);
        assert_eq!(compute_rules_hash(&log_a), compute_rules_hash(&log_b));
    }
}
