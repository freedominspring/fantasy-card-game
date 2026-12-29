//! Peer-to-peer atomic trading and append-only hash-chained trade ledger.
//!
//! Spec rules:
//! - Up to 10 cards per side; one-sided gifts are allowed.
//! - Both players lock and confirm; any edit unlocks and clears confirmations.
//! - Two-phase commit ensures cards are never lost or duplicated.
//! - Append-only SHA-256 hash-chained log records every completed trade.

use crate::collection::{CollectionError, DeviceCollection, TransferRecord};
use fcg_core::card::CardDatabase;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write;
use thiserror::Error;

pub const MAX_CARDS_PER_SIDE: usize = 10;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TradeError {
    #[error("Cannot offer more than {MAX_CARDS_PER_SIDE} cards per side")]
    TooManyCards,
    #[error("Trade offer must be locked by both parties before confirming")]
    NotLocked,
    #[error("Both parties must confirm before committing")]
    NotConfirmed,
    #[error("Collection error during trade: {0}")]
    Collection(#[from] CollectionError),
}

/// Interactive trade offer state machine before atomic commit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeSession {
    pub trade_id: String,
    pub serials_from_a: Vec<String>,
    pub serials_from_b: Vec<String>,
    pub locked_a: bool,
    pub locked_b: bool,
    pub confirmed_a: bool,
    pub confirmed_b: bool,
}

impl TradeSession {
    pub fn new(trade_id: impl Into<String>) -> Self {
        Self {
            trade_id: trade_id.into(),
            ..Default::default()
        }
    }

    /// Edit party A's offered serials. Any edit unlocks and clears both confirmations!
    pub fn set_offer_a(&mut self, serials: Vec<String>) -> Result<(), TradeError> {
        if serials.len() > MAX_CARDS_PER_SIDE {
            return Err(TradeError::TooManyCards);
        }
        self.serials_from_a = serials;
        self.unlock_all();
        Ok(())
    }

    /// Edit party B's offered serials. Any edit unlocks and clears both confirmations!
    pub fn set_offer_b(&mut self, serials: Vec<String>) -> Result<(), TradeError> {
        if serials.len() > MAX_CARDS_PER_SIDE {
            return Err(TradeError::TooManyCards);
        }
        self.serials_from_b = serials;
        self.unlock_all();
        Ok(())
    }

    fn unlock_all(&mut self) {
        self.locked_a = false;
        self.locked_b = false;
        self.confirmed_a = false;
        self.confirmed_b = false;
    }

    pub fn lock(&mut self, is_a: bool) {
        if is_a {
            self.locked_a = true;
        } else {
            self.locked_b = true;
        }
    }

    pub fn confirm(&mut self, is_a: bool) -> Result<(), TradeError> {
        if !self.locked_a || !self.locked_b {
            return Err(TradeError::NotLocked);
        }
        if is_a {
            self.confirmed_a = true;
        } else {
            self.confirmed_b = true;
        }
        Ok(())
    }

    /// Execute an atomic two-phase swap between `col_a` and `col_b` and append
    /// a hash-chained entry to both players' `TradeLedger`s.
    pub fn commit_atomic(
        &self,
        db: &CardDatabase,
        col_a: &mut DeviceCollection,
        col_b: &mut DeviceCollection,
        ledger_a: &mut TradeLedger,
        ledger_b: &mut TradeLedger,
        timestamp_secs: u64,
    ) -> Result<TradeLogEntry, TradeError> {
        if !self.locked_a || !self.locked_b {
            return Err(TradeError::NotLocked);
        }
        if !self.confirmed_a || !self.confirmed_b {
            return Err(TradeError::NotConfirmed);
        }

        // Phase 1 (Prepare): Clone both collections and test the full transfer atomically.
        let mut trial_a = col_a.clone();
        let mut trial_b = col_b.clone();

        let mut moving_a_to_b = Vec::new();
        for s in &self.serials_from_a {
            let mut inst = trial_a.remove_for_trade(s)?;
            inst.transfer_history.push(TransferRecord {
                trade_id: self.trade_id.clone(),
                from_device: col_a.device_id.clone(),
                to_device: col_b.device_id.clone(),
                timestamp_secs,
                signature: format!("sig-{}-{}", col_a.device_id, self.trade_id),
            });
            moving_a_to_b.push(inst);
        }

        let mut moving_b_to_a = Vec::new();
        for s in &self.serials_from_b {
            let mut inst = trial_b.remove_for_trade(s)?;
            inst.transfer_history.push(TransferRecord {
                trade_id: self.trade_id.clone(),
                from_device: col_b.device_id.clone(),
                to_device: col_a.device_id.clone(),
                timestamp_secs,
                signature: format!("sig-{}-{}", col_b.device_id, self.trade_id),
            });
            moving_b_to_a.push(inst);
        }

        for inst in moving_a_to_b {
            trial_b.receive_from_trade(db, inst)?;
        }
        for inst in moving_b_to_a {
            trial_a.receive_from_trade(db, inst)?;
        }

        // Phase 2 (Commit): Swap in the validated collections and append to both ledgers!
        *col_a = trial_a;
        *col_b = trial_b;

        let entry = ledger_a.append(
            &self.trade_id,
            timestamp_secs,
            &col_a.device_id,
            &col_b.device_id,
            self.serials_from_a.clone(),
            self.serials_from_b.clone(),
        );
        ledger_b.append(
            &self.trade_id,
            timestamp_secs,
            &col_a.device_id,
            &col_b.device_id,
            self.serials_from_a.clone(),
            self.serials_from_b.clone(),
        );
        Ok(entry)
    }
}

/// One immutable record in a device's append-only hash-chained trade ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeLogEntry {
    pub trade_id: String,
    pub timestamp_secs: u64,
    pub party_a: String,
    pub party_b: String,
    pub serials_a_to_b: Vec<String>,
    pub serials_b_to_a: Vec<String>,
    pub prev_hash: String,
    pub entry_hash: String,
}

/// Append-only SHA-256 hash-chained trade log.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeLedger {
    pub entries: Vec<TradeLogEntry>,
}

impl TradeLedger {
    pub fn append(
        &mut self,
        trade_id: &str,
        timestamp_secs: u64,
        party_a: &str,
        party_b: &str,
        serials_a_to_b: Vec<String>,
        serials_b_to_a: Vec<String>,
    ) -> TradeLogEntry {
        let prev_hash = self
            .entries
            .last()
            .map(|e| e.entry_hash.clone())
            .unwrap_or_else(|| "GENESIS".to_string());
        let entry_hash = compute_entry_hash(
            &prev_hash,
            trade_id,
            timestamp_secs,
            party_a,
            party_b,
            &serials_a_to_b,
            &serials_b_to_a,
        );
        let entry = TradeLogEntry {
            trade_id: trade_id.to_string(),
            timestamp_secs,
            party_a: party_a.to_string(),
            party_b: party_b.to_string(),
            serials_a_to_b,
            serials_b_to_a,
            prev_hash,
            entry_hash,
        };
        self.entries.push(entry.clone());
        entry
    }

    /// Verify every hash link in the chain (returns false if any entry was tampered with).
    pub fn verify_chain(&self) -> bool {
        let mut expected_prev = "GENESIS".to_string();
        for e in &self.entries {
            if e.prev_hash != expected_prev {
                return false;
            }
            let recomputed = compute_entry_hash(
                &e.prev_hash,
                &e.trade_id,
                e.timestamp_secs,
                &e.party_a,
                &e.party_b,
                &e.serials_a_to_b,
                &e.serials_b_to_a,
            );
            if e.entry_hash != recomputed {
                return false;
            }
            expected_prev = e.entry_hash.clone();
        }
        true
    }
}

fn compute_entry_hash(
    prev_hash: &str,
    trade_id: &str,
    timestamp_secs: u64,
    party_a: &str,
    party_b: &str,
    serials_a_to_b: &[String],
    serials_b_to_a: &[String],
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prev_hash.as_bytes());
    hasher.update(b"|");
    hasher.update(trade_id.as_bytes());
    hasher.update(b"|");
    hasher.update(timestamp_secs.to_le_bytes());
    hasher.update(b"|");
    hasher.update(party_a.as_bytes());
    hasher.update(b"|");
    hasher.update(party_b.as_bytes());
    for s in serials_a_to_b {
        hasher.update(b"|A:");
        hasher.update(s.as_bytes());
    }
    for s in serials_b_to_a {
        hasher.update(b"|B:");
        hasher.update(s.as_bytes());
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(hex, "{:02x}", b);
    }
    hex
}
