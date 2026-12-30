//! LAN protocol for two-player duels and trading.
//!
//! Discovery uses UDP broadcasts. A TCP connection must exchange matching versions
//! before the host invites a duel or opens a trade. Use a trusted network: this
//! transport does not authenticate peers or encrypt messages.

pub mod transport;

use fcg_core::state::{
    Action, ActionLogEntry, CombatState, EssencePool, GameResult, GameState, Permanent, Phase,
    PlayerId, StackItem, TimeOfDay,
};
use fcg_core::stats::{MatchStats, ProgressionSnapshot};
use fcg_progression::collection::CardInstance;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::{self, Write};

/// Default LAN discovery UDP port and TCP match port.
pub const DISCOVERY_UDP_PORT: u16 = 41_900;
pub const MATCH_TCP_PORT: u16 = 41_901;
pub const PROTOCOL_VERSION: u16 = 3;
pub const RECONNECT_TIMEOUT_SECS: u64 = 120;
pub const GAME_SEMVER: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_URL: &str = "https://github.com/freedominspring/fantasy-card-game/releases";

fn sha256_hex(chunks: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for c in chunks {
        hasher.update(c);
    }
    let mut hex = String::with_capacity(64);
    for b in hasher.finalize() {
        let _ = write!(hex, "{:02x}", b);
    }
    hex
}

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

/// Both peers prepare the exact same offers, always in host/guest order.
pub fn trade_offer_hash(
    trade_id: &str,
    host_offer: &[CardInstance],
    guest_offer: &[CardInstance],
) -> String {
    let bytes = serde_json::to_vec(&(trade_id, host_offer, guest_offer))
        .expect("card instances contain only serializable data");
    sha256_hex(&[&bytes])
}

/// Compute the canonical SHA-256 hex digest of `cards.json`.
pub fn compute_card_data_sha256(cards_json: &str) -> String {
    sha256_hex(&[cards_json.as_bytes()])
}

/// Compute a deterministic rules-engine build hash tying together the engine version
/// and protocol version so engine rule changes never silently desync LAN peers.
pub fn compute_rules_engine_hash() -> String {
    sha256_hex(&[
        b"fcg-core:",
        env!("CARGO_PKG_VERSION").as_bytes(),
        b":proto:",
        &PROTOCOL_VERSION.to_le_bytes(),
    ])
}

/// Legacy helper kept for audit log hashing: SHA-256 over protocol version + payload.
pub fn compute_rules_hash(cards_json: &str) -> String {
    sha256_hex(&[&PROTOCOL_VERSION.to_le_bytes(), cards_json.as_bytes()])
}

/// Full version fingerprint exchanged in every LAN discovery beacon and pairing handshake.
/// Both peers must match on ALL four fields before starting a duel or trade.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionIdentity {
    pub game_semver: String,
    pub protocol_version: u16,
    pub card_data_sha256: String,
    pub rules_engine_hash: String,
}

impl VersionIdentity {
    /// Build the local device's `VersionIdentity` from its canonical `cards.json`.
    pub fn current(cards_json: &str) -> Self {
        Self {
            game_semver: GAME_SEMVER.to_string(),
            protocol_version: PROTOCOL_VERSION,
            card_data_sha256: compute_card_data_sha256(cards_json),
            rules_engine_hash: compute_rules_engine_hash(),
        }
    }
}

/// Specific field(s) that differed during the LAN version handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VersionMismatchField {
    GameSemver,
    ProtocolVersion,
    CardDataHash,
    RulesEngineHash,
}

/// Detailed version mismatch error shown on both devices when a peer runs a different version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionMismatch {
    pub local: VersionIdentity,
    pub remote: VersionIdentity,
    pub mismatches: Vec<VersionMismatchField>,
}

impl VersionMismatch {
    /// Clear, user-facing message shown on both devices, including a Releases page hint.
    pub fn user_message(&self) -> String {
        let mut msg = format!(
            "Version mismatch: you have v{}, opponent has v{} — both players need the same version.",
            self.local.game_semver, self.remote.game_semver
        );
        if !self.mismatches.contains(&VersionMismatchField::GameSemver) {
            msg.push_str(" (Card data, protocol, or rules-engine build differs.)");
        }
        msg.push_str(&format!(
            " Download the latest matching release at {}",
            RELEASES_URL
        ));
        msg
    }
}

impl fmt::Display for VersionMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for VersionMismatch {}

/// Verify that two LAN peers share the exact same game semver, protocol version,
/// card-data SHA-256, and rules-engine build hash. Refuses to start a match or trade if any differ.
#[allow(clippy::result_large_err)]
pub fn verify_peer_version(
    local: &VersionIdentity,
    remote: &VersionIdentity,
) -> Result<(), VersionMismatch> {
    let mut mismatches = Vec::new();
    if local.game_semver != remote.game_semver {
        mismatches.push(VersionMismatchField::GameSemver);
    }
    if local.protocol_version != remote.protocol_version {
        mismatches.push(VersionMismatchField::ProtocolVersion);
    }
    if local.card_data_sha256 != remote.card_data_sha256 {
        mismatches.push(VersionMismatchField::CardDataHash);
    }
    if local.rules_engine_hash != remote.rules_engine_hash {
        mismatches.push(VersionMismatchField::RulesEngineHash);
    }
    if mismatches.is_empty() {
        Ok(())
    } else {
        Err(VersionMismatch {
            local: local.clone(),
            remote: remote.clone(),
            mismatches,
        })
    }
}

/// UDP broadcast / mDNS TXT record payload advertised by a hosting device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryBeacon {
    pub version: VersionIdentity,
    pub host_device_id: String,
    pub host_display_name: String,
    pub tcp_port: u16,
    pub mode: SessionMode,
}

/// Discovery list row rendered by the LAN lobby UI.
/// Incompatible peers remain visible, greyed out with their version label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPeer {
    pub beacon: DiscoveryBeacon,
    pub compatible: bool,
    pub greyed_out: bool,
    pub version_label: String,
    pub mismatch_reason: Option<String>,
}

/// Evaluate a discovered LAN beacon against the local device's `VersionIdentity`.
pub fn evaluate_discovered_peer(
    local: &VersionIdentity,
    beacon: DiscoveryBeacon,
) -> DiscoveredPeer {
    let version_label = format!("v{}", beacon.version.game_semver);
    match verify_peer_version(local, &beacon.version) {
        Ok(()) => DiscoveredPeer {
            beacon,
            compatible: true,
            greyed_out: false,
            version_label,
            mismatch_reason: None,
        },
        Err(err) => DiscoveredPeer {
            beacon,
            compatible: false,
            greyed_out: true,
            version_label,
            mismatch_reason: Some(err.user_message()),
        },
    }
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Public sources only. Do not transmit the engine's private event stream.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_hits: Vec<fcg_core::state::PlayerHit>,
    pub result: Option<GameResult>,
    pub last_seq: u64,
    /// Engine-legal actions for the viewer. Empty unless the viewer has priority.
    #[serde(default)]
    pub legal_actions: Vec<Action>,
    /// At game over send the viewer's statistics, never the full game log.
    /// The guest fills in elapsed time and progression from their own device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_stats: Option<Box<MatchStats>>,
    #[serde(default)]
    pub viewer_conceded: bool,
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
            player_hits: state.player_hits.clone(),
            result: state.result,
            last_seq: state.log.len() as u64,
            legal_actions: Vec::new(),
            final_stats: None,
            viewer_conceded: state
                .log
                .last()
                .is_some_and(|e| e.actor == viewer && e.action == Action::Concede),
        }
    }

    /// Auto-pass only an uncontested priority window, never a combat or discard decision.
    pub fn can_auto_pass(&self) -> bool {
        self.priority_player == self.viewer
            && self.result.is_none()
            && fcg_core::ux::forced_pass(self.phase, &self.legal_actions)
    }

    /// Build the viewer's projection together with that viewer's legal actions.
    pub fn from_state_with_actions(
        db: &fcg_core::card::CardDatabase,
        state: &GameState,
        viewer: PlayerId,
    ) -> Self {
        let mut view = Self::from_state(state, viewer);
        if state.is_over() {
            view.final_stats = Some(Box::new(MatchStats::compute(
                db,
                state,
                viewer,
                0,
                ProgressionSnapshot::default(),
            )));
        } else if state.priority_player == viewer {
            view.legal_actions = state.legal_actions(db);
        }
        view
    }
}

/// Top-level wire envelope sent over LAN TCP between host and guest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NetMessage {
    /// Guest initiates pairing, host replies with its own identity and version.
    PairingHello {
        version: VersionIdentity,
        device_id: String,
        display_name: String,
        public_key_hex: String,
    },
    /// Step 1b: Host immediately rejects pairing if any version fingerprint field differs.
    VersionMismatchRejected {
        host_version: VersionIdentity,
        guest_version: VersionIdentity,
        reason: String,
    },
    /// The guest only reveals its active deck after accepting the invitation.
    DuelInvite,
    /// Host creates a shared trade ID for both sides.
    TradeOpened {
        trade_id: String,
    },
    /// Reserved for a future pairing code exchange.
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
    /// Live trade messages. Both peers prepare before the host decides.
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
    /// A guest with a durable prepare asks the original host for its saved decision.
    TradeStatusRequest {
        trade_id: String,
    },
    TradeStatus {
        trade_id: String,
        committed: bool,
    },
    TradeAbort {
        trade_id: String,
        reason: String,
    },
}

/// Host-side handshake gate: validates a guest's `PairingHello` before any
/// deck commitment or trade can begin.
#[allow(clippy::result_large_err)]
pub fn validate_pairing_hello(
    host_version: &VersionIdentity,
    msg: &NetMessage,
) -> Result<(), NetMessage> {
    let NetMessage::PairingHello { version, .. } = msg else {
        return Err(NetMessage::ActionRejected {
            expected_seq: 0,
            reason: "Expected LAN version handshake".into(),
        });
    };
    verify_peer_version(host_version, version).map_err(|err| NetMessage::VersionMismatchRejected {
        host_version: host_version.clone(),
        guest_version: version.clone(),
        reason: err.user_message(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use fcg_core::card::{CardDatabase, Faction};
    use fcg_core::deck::build_starter_deck;

    #[test]
    fn discovery_beacon_and_net_messages_roundtrip_json() {
        let ver = VersionIdentity::current(r#"{"cards":[]}"#);
        let beacon = DiscoveryBeacon {
            version: ver.clone(),
            host_device_id: "phone-tim".into(),
            host_display_name: "Tim".into(),
            tcp_port: MATCH_TCP_PORT,
            mode: SessionMode::Duel,
        };
        let encoded = serde_json::to_string(&beacon).unwrap();
        let decoded: DiscoveryBeacon = serde_json::from_str(&encoded).unwrap();
        assert_eq!(beacon, decoded);

        let msgs = vec![
            NetMessage::PairingHello {
                version: ver.clone(),
                device_id: "phone-guest".into(),
                display_name: "Guest".into(),
                public_key_hex: "deadbeef".into(),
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
    fn version_handshake_accepts_identical_and_rejects_every_field_mismatch() {
        let json = include_str!("../../../data/cards.json");
        let local = VersionIdentity::current(json);

        // 1. Exact match succeeds
        assert!(verify_peer_version(&local, &local).is_ok());
        let ok_hello = NetMessage::PairingHello {
            version: local.clone(),
            device_id: "guest".into(),
            display_name: "Guest".into(),
            public_key_hex: "aa".into(),
        };
        assert!(validate_pairing_hello(&local, &ok_hello).is_ok());
        assert!(validate_pairing_hello(&local, &NetMessage::DuelInvite).is_err());

        // 2. Game semver mismatch
        let mut diff_semver = local.clone();
        diff_semver.game_semver = "0.3.2".into();
        let err = verify_peer_version(&local, &diff_semver).unwrap_err();
        assert_eq!(err.mismatches, vec![VersionMismatchField::GameSemver]);
        let msg = err.user_message();
        assert!(msg.contains(&format!("v{}", local.game_semver)));
        assert!(msg.contains("v0.3.2"));
        assert!(msg.contains(RELEASES_URL));

        // 3. Protocol version mismatch
        let mut diff_proto = local.clone();
        diff_proto.protocol_version += 1;
        let err = verify_peer_version(&local, &diff_proto).unwrap_err();
        assert_eq!(err.mismatches, vec![VersionMismatchField::ProtocolVersion]);

        // 4. Card data SHA-256 mismatch
        let mut diff_cards = local.clone();
        diff_cards.card_data_sha256 = compute_card_data_sha256(r#"{"cards":["tampered"]}"#);
        let err = verify_peer_version(&local, &diff_cards).unwrap_err();
        assert_eq!(err.mismatches, vec![VersionMismatchField::CardDataHash]);

        // 5. Rules engine build hash mismatch
        let mut diff_rules = local.clone();
        diff_rules.rules_engine_hash = "0000deadbeef".into();
        let err = verify_peer_version(&local, &diff_rules).unwrap_err();
        assert_eq!(err.mismatches, vec![VersionMismatchField::RulesEngineHash]);

        // 6. PairingHello gate returns VersionMismatchRejected wire message
        let bad_hello = NetMessage::PairingHello {
            version: diff_semver.clone(),
            device_id: "guest".into(),
            display_name: "Guest".into(),
            public_key_hex: "aa".into(),
        };
        let rej = validate_pairing_hello(&local, &bad_hello).unwrap_err();
        assert!(matches!(rej, NetMessage::VersionMismatchRejected { .. }));

        // 7. Discovery list still shows incompatible peer, greyed out with version label
        let peer_ok = evaluate_discovered_peer(
            &local,
            DiscoveryBeacon {
                version: local.clone(),
                host_device_id: "h1".into(),
                host_display_name: "Same".into(),
                tcp_port: MATCH_TCP_PORT,
                mode: SessionMode::Duel,
            },
        );
        assert!(peer_ok.compatible && !peer_ok.greyed_out);

        let peer_old = evaluate_discovered_peer(
            &local,
            DiscoveryBeacon {
                version: diff_semver,
                host_device_id: "h2".into(),
                host_display_name: "OldPhone".into(),
                tcp_port: MATCH_TCP_PORT,
                mode: SessionMode::Trade,
            },
        );
        assert!(!peer_old.compatible && peer_old.greyed_out);
        assert_eq!(peer_old.version_label, "v0.3.2");
        assert!(peer_old
            .mismatch_reason
            .unwrap()
            .contains("Version mismatch"));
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

        let env = NetMessage::StateUpdate {
            view: Box::new(view_p0.clone()),
        };
        let encoded = serde_json::to_string(&env).unwrap();
        let decoded: NetMessage = serde_json::from_str(&encoded).unwrap();
        assert_eq!(env, decoded);
    }

    #[test]
    fn guest_auto_pass_waits_for_priority_and_skips_only_forced_passes() {
        let db = CardDatabase::from_json(include_str!("../../../data/cards.json")).unwrap();
        let deck = build_starter_deck(&db, Faction::Frost);
        let state = GameState::new(&db, deck.clone(), deck, 10).unwrap();
        let mut view = PlayerView::from_state(&state, PlayerId::P1);
        view.phase = Phase::FirstBuild;
        view.priority_player = PlayerId::P1;
        assert!(!view.can_auto_pass());
        view.legal_actions.push(Action::PassPriority);
        assert!(view.can_auto_pass());
        view.priority_player = PlayerId::P0;
        assert!(!view.can_auto_pass());
        view.priority_player = PlayerId::P1;
        view.phase = Phase::BattleDeclareBlockers;
        assert!(view.can_auto_pass());
        view.legal_actions.push(Action::DeclareBlockers {
            assignments: vec![(3, 2)],
        });
        assert!(!view.can_auto_pass());
        view.legal_actions.pop();
        view.phase = Phase::FirstBuild;
        view.legal_actions.push(Action::PlayLand { hand_index: 0 });
        assert!(!view.can_auto_pass());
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
