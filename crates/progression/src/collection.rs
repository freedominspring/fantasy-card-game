//! Per-device card collection, serial-numbered instances, and mint/ownership caps.
//!
//! Spec rules:
//! - Basic Lands have unlimited mint and ownership supply.
//! - Non-basic cards have a per-device mint cap (e.g. 138 Folk, 89 Choice,
//!   52/36 Renowned, 24/17 Crown) and an ownership cap of `mint_cap + 20`.
//! - Receiving a card in a trade never consumes the receiver's mint supply.
//! - Trading a card away never refunds the sender's mint supply.
//! - Every minted copy carries a unique serial number so duplicates are rejected.

use fcg_core::card::{CardDatabase, Rarity};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use thiserror::Error;

/// One hop in a card copy's signed transfer history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferRecord {
    pub trade_id: String,
    pub from_device: String,
    pub to_device: String,
    pub timestamp_secs: u64,
    pub signature: String,
}

/// A single owned physical-style card copy with a unique serial number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardInstance {
    pub serial: String,
    pub set_id: String,
    pub card_id: String,
    pub origin_device_id: String,
    pub transfer_history: Vec<TransferRecord>,
}

/// Per-set mint counters so every 1,000-card set has its own independent 10-year clock.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetMintLedger {
    pub set_id: String,
    pub minted_by_card: HashMap<String, u32>,
    pub total_minted: u64,
    pub next_serial_seq: u64,
}

/// Complete per-device collection state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCollection {
    pub device_id: String,
    pub sets: HashMap<String, SetMintLedger>,
    pub owned: Vec<CardInstance>,
    /// Fast lookup to reject duplicate serial numbers immediately.
    known_serials: HashSet<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CollectionError {
    #[error("Not enough available cards to build a legal starter deck")]
    InsufficientStarterSupply,
    #[error("Unknown card ID '{0}'")]
    UnknownCard(String),
    #[error("Mint supply cap exhausted for card '{0}' in set '{1}'")]
    MintCapExhausted(String, String),
    #[error("Ownership cap exhausted for card '{0}'")]
    OwnershipCapExhausted(String),
    #[error("Duplicate card serial '{0}' rejected")]
    DuplicateSerial(String),
    #[error("Serial '{0}' is not owned by this device")]
    SerialNotOwned(String),
}

impl DeviceCollection {
    pub fn new(device_id: impl Into<String>) -> Self {
        Self {
            device_id: device_id.into(),
            sets: HashMap::new(),
            owned: Vec::new(),
            known_serials: HashSet::new(),
        }
    }

    /// Number of copies of `card_id` currently owned on this device.
    pub fn owned_count(&self, card_id: &str) -> u32 {
        self.owned.iter().filter(|c| c.card_id == card_id).count() as u32
    }

    /// Number of copies of `card_id` ever minted on this device for `set_id`.
    pub fn minted_count(&self, set_id: &str, card_id: &str) -> u32 {
        self.sets
            .get(set_id)
            .and_then(|s| s.minted_by_card.get(card_id))
            .copied()
            .unwrap_or(0)
    }

    /// Remaining per-device mint supply for a non-basic card (0 for Basic Lands or exhausted cards).
    pub fn remaining_mint_supply(&self, db: &CardDatabase, set_id: &str, card_id: &str) -> u32 {
        let Some(card) = db.get(card_id) else {
            return 0;
        };
        let Some(cap) = card.supply_cap else {
            return 0;
        };
        cap.saturating_sub(self.minted_count(set_id, card_id))
    }

    /// Total remaining non-basic mint supply across an entire 1,000-card set.
    pub fn remaining_set_supply(&self, db: &CardDatabase, set_id: &str) -> u64 {
        db.all()
            .iter()
            .filter(|c| c.rarity != Rarity::Basic)
            .map(|c| self.remaining_mint_supply(db, set_id, &c.id) as u64)
            .sum()
    }

    /// Mint a brand-new copy on this device (from a booster, starter deck, or campaign reward).
    pub fn mint_card(
        &mut self,
        db: &CardDatabase,
        set_id: &str,
        card_id: &str,
    ) -> Result<CardInstance, CollectionError> {
        let card = db
            .get(card_id)
            .ok_or_else(|| CollectionError::UnknownCard(card_id.to_string()))?;

        // Check mint cap & ownership cap for non-basic cards
        if let Some(mint_cap) = card.supply_cap {
            if self.minted_count(set_id, card_id) >= mint_cap {
                return Err(CollectionError::MintCapExhausted(
                    card_id.to_string(),
                    set_id.to_string(),
                ));
            }
        }
        if let Some(own_cap) = card.ownership_cap {
            if self.owned_count(card_id) >= own_cap {
                return Err(CollectionError::OwnershipCapExhausted(card_id.to_string()));
            }
        }

        let ledger = self
            .sets
            .entry(set_id.to_string())
            .or_insert_with(|| SetMintLedger {
                set_id: set_id.to_string(),
                ..Default::default()
            });
        ledger.next_serial_seq += 1;
        let serial = format!(
            "{}-{}-{}-{:06}",
            self.device_id, set_id, card_id, ledger.next_serial_seq
        );
        if !self.known_serials.insert(serial.clone()) {
            return Err(CollectionError::DuplicateSerial(serial));
        }

        *ledger
            .minted_by_card
            .entry(card_id.to_string())
            .or_insert(0) += 1;
        if card.rarity != Rarity::Basic {
            ledger.total_minted += 1;
        }

        let inst = CardInstance {
            serial,
            set_id: set_id.to_string(),
            card_id: card_id.to_string(),
            origin_device_id: self.device_id.clone(),
            transfer_history: Vec::new(),
        };
        self.owned.push(inst.clone());
        Ok(inst)
    }

    /// Remove a card copy being traded away. Never refunds `minted_by_card`!
    pub fn remove_for_trade(&mut self, serial: &str) -> Result<CardInstance, CollectionError> {
        let pos = self
            .owned
            .iter()
            .position(|c| c.serial == serial)
            .ok_or_else(|| CollectionError::SerialNotOwned(serial.to_string()))?;
        let inst = self.owned.remove(pos);
        self.known_serials.remove(serial);
        Ok(inst)
    }

    /// Receive a card copy from a trade. Never consumes this device's mint supply,
    /// but strictly enforces `ownership_cap` and rejects duplicate serials!
    pub fn receive_from_trade(
        &mut self,
        db: &CardDatabase,
        inst: CardInstance,
    ) -> Result<(), CollectionError> {
        let card = db
            .get(&inst.card_id)
            .ok_or_else(|| CollectionError::UnknownCard(inst.card_id.clone()))?;
        if self.known_serials.contains(&inst.serial) {
            return Err(CollectionError::DuplicateSerial(inst.serial));
        }
        if let Some(own_cap) = card.ownership_cap {
            if self.owned_count(&inst.card_id) >= own_cap {
                return Err(CollectionError::OwnershipCapExhausted(inst.card_id));
            }
        }
        self.known_serials.insert(inst.serial.clone());
        self.owned.push(inst);
        Ok(())
    }
}
