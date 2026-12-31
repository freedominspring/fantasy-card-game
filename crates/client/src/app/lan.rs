//! LAN lobby, duel and trade transitions. Only the host initiates sessions.
use super::*;
use crate::lan_session::{persist_pending_trade, prepare_local_trade, PendingLanTrade};
use fcg_progression::collection::CardInstance;
use fcg_progression::trade::MAX_CARDS_PER_SIDE;

impl GameAppState {
    pub(super) fn leave_lan(&mut self, message: String) {
        self.lan.disconnect();
        self.lan_ui.connected_peer_name = None;
        self.lan_ui.is_hosting = false;
        self.lan_ui.status_banner = if self.profile.pending_lan_trade.is_some() {
            format!("{message} Reconnect to your trading partner to check the pending trade.")
        } else {
            message
        };
        self.trade_ui = default();
        self.picker = None;
        self.screen = AppScreen::LanLobby;
        self.dirty = true;
    }

    fn send_lan(&mut self, message: NetMessage) -> bool {
        if let Err(reason) = self.lan.send(&message) {
            self.leave_lan(reason);
            return false;
        }
        true
    }

    pub(super) fn invite_or_join_duel(&mut self) {
        if !self.lan.handshake_ok || self.screen != AppScreen::LanLobby {
            return;
        }
        self.dirty = true;
        if let Err(error) = self.profile.deck_status(&self.db) {
            self.lan_ui.status_banner = format!("Edit your deck before playing. {error}");
            return;
        }
        if self.lan.is_host {
            if !self.lan.duel_invited && self.send_lan(NetMessage::DuelInvite) {
                self.lan.duel_invited = true;
                self.lan_ui.status_banner = "Waiting for your guest to accept the duel.".into();
            }
        } else if self.lan.duel_invited
            && self.send_lan(NetMessage::DeckReveal {
                deck_card_ids: self.profile.active_deck.clone(),
                shuffle_nonce: String::new(),
            })
        {
            self.lan.duel_invited = false;
            self.match_mode = MatchMode::LanGuest;
            self.match_state = None;
            self.lan.guest_view = None;
            self.match_started_at = Some(Instant::now());
            self.active_play_accum = 0.0;
            self.profile.play_timer.current_match_secs = 0;
            self.cinema.clear();
            self.combat_report.clear();
            self.profile.play_timer.record_action();
            self.victory_state = None;
            self.picker = None;
            self.screen = AppScreen::Match;
            self.status_banner = "Waiting for the host to deal opening hands.".into();
        }
    }

    fn receive_guest_action(&mut self, expected_seq: u64, action: Action) {
        let Some(state) = &mut self.match_state else {
            return;
        };
        if self.match_mode != MatchMode::LanHost
            || self.screen != AppScreen::Match
            || state.is_over()
        {
            return;
        }
        let seq = state.log.len() as u64;
        let result = if expected_seq != seq {
            Err("The board changed. Choose another move.".to_owned())
        } else if state.priority_player != PlayerId::P1 && action != Action::Concede {
            Err("Wait until you have priority.".to_owned())
        } else {
            if action == Action::Concede {
                state.priority_player = PlayerId::P1;
            }
            state
                .apply_action(&self.db, action)
                .map_err(|e| e.to_string())
        };
        if let Err(reason) = result {
            let _ = self.lan.send(&NetMessage::ActionRejected {
                expected_seq: seq,
                reason,
            });
        }
        self.lan.sync_host_state(&self.db, state);
        let over = state.is_over();
        self.drain_engine_events();
        if over {
            self.finish_match(false);
        }
        self.dirty = true;
    }

    fn receive_guest_view(&mut self, mut view: fcg_net::PlayerView) {
        if self.screen != AppScreen::Match || self.match_mode != MatchMode::LanGuest {
            return;
        }
        self.dirty = true;
        if let Some(mut stats) = view.final_stats.take() {
            self.picker = None;
            let won = stats.outcome == MatchOutcome::Victory;
            let early = view.viewer_conceded && view.round < 3;
            let prog = self.award_match_rewards(won, view.round, early);
            stats.apply_progression(prog);
            stats.duration_secs = self
                .match_started_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0);
            self.record_quest_progress(&stats, early);
            self.pending_sfx.push(
                match stats.outcome {
                    MatchOutcome::Victory => "victory_fanfare",
                    MatchOutcome::Defeat => "defeat_sting",
                    MatchOutcome::Draw => "draw_chime",
                }
                .into(),
            );
            self.victory_state = Some(VictoryScreenState::new(
                *stats,
                self.difficulty,
                self.match_mode,
            ));
            self.screen = AppScreen::VictorySummary;
        } else if let Some(picker) = self.picker.as_mut() {
            let before = picker.options.len();
            picker
                .options
                .retain(|o| crate::polish::guest_action_is_legal(&view, &o.action));
            if picker.options.is_empty() {
                self.picker = None;
            } else if before != picker.options.len() {
                self.picker_focus = 0;
                self.nav.key = None;
            }
        } else if self.lan.guest_view.is_none() {
            self.status_banner = "LAN duel. You are player 2.".into();
            self.pending_sfx.push("turn_start".into());
        }
        cinematics::guest_update(self, &view);
        self.auto_pass_cooldown = 0.5;
        self.lan.guest_view = Some(view);
    }

    pub(super) fn poll_lan(&mut self) {
        let mode = if self.screen == AppScreen::LanTrade {
            SessionMode::Trade
        } else {
            SessionMode::Duel
        };
        for event in self.lan.poll(&self.profile, mode) {
            self.dirty = true;
            match event {
                LanEvent::Connected { peer_name, is_host } => {
                    self.lan_ui.connected_peer_name = Some(peer_name.clone());
                    let next = if is_host {
                        "Invite your guest to a duel or open a trade."
                    } else {
                        "Waiting for the host to invite you to a duel or open a trade."
                    };
                    self.lan_ui.status_banner = format!("Connected to {peer_name}. {next}");
                    if let Some(pending) = &self.profile.pending_lan_trade {
                        if Some(&pending.host_id) == self.lan.peer_device_id.as_ref() {
                            self.lan_ui.status_banner =
                                "Checking the last trade with your partner.".into();
                            self.send_lan(NetMessage::TradeStatusRequest {
                                trade_id: pending.trade_id.clone(),
                            });
                        } else {
                            self.lan_ui.status_banner = "Trading paused. Reconnect to your previous trading partner to finish a pending trade.".into();
                        }
                    }
                }
                LanEvent::VersionRejected { reason } => self.leave_lan(reason),
                LanEvent::DuelInvited if self.screen == AppScreen::LanLobby => {
                    self.lan.duel_invited = true;
                    self.lan_ui.status_banner =
                        "The host invited you to a duel. Accept or disconnect.".into();
                }
                LanEvent::MatchStartedHost { guest_deck } if self.screen == AppScreen::LanLobby => {
                    self.start_lan_host_match(guest_deck);
                }
                LanEvent::GuestViewUpdated(view) => self.receive_guest_view(*view),
                LanEvent::GuestActionReceived {
                    expected_seq,
                    action,
                } => self.receive_guest_action(expected_seq, action),
                LanEvent::ActionRejected(reason) => self.status_banner = reason,
                LanEvent::Trade(message) => self.receive_trade_message(message),
                LanEvent::Disconnected { reason } => {
                    self.leave_lan(format!("LAN disconnected. {reason}"))
                }
                _ => {}
            }
        }
    }

    pub(super) fn open_trade(&mut self) {
        if self.screen != AppScreen::LanLobby
            || !self.lan.is_host
            || !self.lan.handshake_ok
            || self.lan.duel_invited
        {
            return;
        }
        if self.profile.pending_lan_trade.is_some() {
            self.lan_ui.status_banner =
                "Reconnect to your previous trading partner to finish a pending trade.".into();
            self.dirty = true;
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let trade_id = format!(
            "{}-{}-{:016x}",
            self.profile.device_id,
            now.as_nanos(),
            self.ai_rng.next_u64()
        );
        if self.send_lan(NetMessage::TradeOpened {
            trade_id: trade_id.clone(),
        }) {
            self.enter_trade(trade_id);
        }
    }

    fn enter_trade(&mut self, trade_id: String) {
        self.trade_page = 0;
        self.trade_ui = LanTradeUiState {
            trade_id,
            status_message:
                "Choose up to ten cards. Lock and confirm only after reviewing both offers.".into(),
            ..default()
        };
        self.screen = AppScreen::LanTrade;
        self.dirty = true;
    }

    fn my_offer(&self) -> Vec<CardInstance> {
        self.profile
            .collection
            .owned
            .iter()
            .filter(|c| self.trade_ui.my_offer_serials.contains(&c.serial))
            .cloned()
            .collect()
    }

    fn offer_hash(&self) -> String {
        let mine = self.my_offer();
        let theirs = &self.trade_ui.peer_offer_cards;
        if self.lan.is_host {
            fcg_net::trade_offer_hash(&self.trade_ui.trade_id, &mine, theirs)
        } else {
            fcg_net::trade_offer_hash(&self.trade_ui.trade_id, theirs, &mine)
        }
    }

    fn reset_locks(&mut self) {
        self.trade_ui.my_locked = false;
        self.trade_ui.peer_locked = false;
        self.trade_ui.my_confirmed = false;
        self.trade_ui.peer_confirmed = false;
        self.trade_ui.status_message = "Offers changed. Both players must lock again.".into();
        self.dirty = true;
    }

    pub(super) fn toggle_trade_offer(&mut self, serial: String) {
        if self.screen != AppScreen::LanTrade || self.trade_ui.my_confirmed {
            return;
        }
        let mine = &mut self.trade_ui.my_offer_serials;
        if let Some(pos) = mine.iter().position(|s| *s == serial) {
            mine.remove(pos);
        } else if mine.len() < MAX_CARDS_PER_SIDE {
            mine.push(serial);
        } else {
            self.trade_ui.status_message = "Offer at most ten cards.".into();
            self.dirty = true;
            return;
        }
        self.reset_locks();
        self.send_lan(NetMessage::TradeOfferUpdate {
            trade_id: self.trade_ui.trade_id.clone(),
            offered_cards: self.my_offer(),
        });
    }

    pub(super) fn lock_offer(&mut self) {
        if self.screen != AppScreen::LanTrade || self.trade_ui.my_locked {
            return;
        }
        if self.send_lan(NetMessage::TradeLock {
            trade_id: self.trade_ui.trade_id.clone(),
        }) {
            self.trade_ui.my_locked = true;
            self.trade_ui.status_message = if self.trade_ui.peer_locked {
                "Both offers locked. Review before confirming.".into()
            } else {
                "Your offer is locked. Waiting for the other player.".into()
            };
            self.dirty = true;
        }
    }

    pub(super) fn confirm_trade(&mut self) {
        if self.screen != AppScreen::LanTrade || self.trade_ui.my_confirmed {
            return;
        }
        self.dirty = true;
        if !(self.trade_ui.my_locked && self.trade_ui.peer_locked) {
            self.trade_ui.status_message = "Both players must lock their offers first.".into();
            return;
        }
        if let Err(error) = prepare_local_trade(
            &self.db,
            &self.profile,
            &self.trade_ui.trade_id,
            &self.trade_ui.my_offer_serials,
            &self.trade_ui.peer_offer_cards,
            self.lan.peer_device_id.as_deref().unwrap_or_default(),
        ) {
            self.trade_ui.status_message = error;
            return;
        }
        if !self.lan.is_host {
            let pending = PendingLanTrade {
                trade_id: self.trade_ui.trade_id.clone(),
                host_id: self.lan.peer_device_id.clone().unwrap_or_default(),
                sent: self.trade_ui.my_offer_serials.clone(),
                received: self.trade_ui.peer_offer_cards.clone(),
            };
            if let Err(error) = persist_pending_trade(&mut self.profile, Some(pending)) {
                self.trade_ui.status_message = error;
                return;
            }
        }
        if self.send_lan(NetMessage::TradePrepare {
            trade_id: self.trade_ui.trade_id.clone(),
            commit_hash: self.offer_hash(),
        }) {
            self.trade_ui.my_confirmed = true;
            self.trade_ui.status_message =
                "Confirmed. Keep both games connected while the trade completes.".into();
            if self.lan.is_host && self.trade_ui.peer_confirmed {
                self.finish_trade();
            }
        }
    }

    fn receive_trade_message(&mut self, msg: NetMessage) {
        if let NetMessage::TradeStatusRequest { trade_id } = msg {
            let committed = self.profile.trade_ledger.entries.iter().any(|entry| {
                entry.trade_id == trade_id
                    && entry.party_a == self.profile.device_id
                    && Some(&entry.party_b) == self.lan.peer_device_id.as_ref()
            });
            self.send_lan(NetMessage::TradeStatus {
                trade_id,
                committed,
            });
            return;
        }
        if let NetMessage::TradeStatus {
            trade_id,
            committed,
        } = msg
        {
            if self.screen == AppScreen::LanLobby {
                self.resolve_pending_trade(&trade_id, committed);
            }
            return;
        }
        if let NetMessage::TradeOpened { trade_id } = msg {
            if self.profile.pending_lan_trade.is_some() {
                self.send_lan(NetMessage::TradeAbort {
                    trade_id,
                    reason: "Your partner has an unresolved trade.".into(),
                });
                return;
            }
            if self.screen == AppScreen::LanLobby
                && !self.lan.is_host
                && !self.lan.duel_invited
                && !trade_id.is_empty()
            {
                self.enter_trade(trade_id);
            }
            return;
        }
        if self.screen != AppScreen::LanTrade {
            return;
        }
        let id = &self.trade_ui.trade_id;
        match msg {
            NetMessage::TradeOfferUpdate {
                trade_id,
                offered_cards,
            } if &trade_id == id => {
                if offered_cards.len() > MAX_CARDS_PER_SIDE {
                    self.abort_trade("Peer exceeded the ten-card offer limit.".into());
                    return;
                }
                if self.clear_guest_prepare() {
                    self.trade_ui.peer_offer_cards = offered_cards;
                    self.reset_locks();
                }
            }
            NetMessage::TradeLock { trade_id } if &trade_id == id => {
                self.trade_ui.peer_locked = true;
                if self.trade_ui.my_locked {
                    self.trade_ui.status_message =
                        "Both offers locked. Review before confirming.".into();
                }
            }
            NetMessage::TradePrepare {
                trade_id,
                commit_hash,
            } if &trade_id == id && self.trade_ui.my_locked && self.trade_ui.peer_locked => {
                if commit_hash != self.offer_hash() {
                    self.abort_trade("Offers did not match. Please start a new trade.".into());
                    return;
                }
                self.trade_ui.peer_confirmed = true;
                if self.lan.is_host && self.trade_ui.my_confirmed {
                    self.finish_trade();
                }
            }
            NetMessage::TradeCommit { trade_id }
                if &trade_id == id
                    && !self.lan.is_host
                    && self.trade_ui.my_confirmed
                    && self.trade_ui.peer_confirmed =>
            {
                self.finish_trade()
            }
            NetMessage::TradeAbort { trade_id, reason } if &trade_id == id => {
                if self.clear_guest_prepare() {
                    self.return_to_lobby(reason);
                }
            }
            _ => {}
        }
    }

    fn clear_guest_prepare(&mut self) -> bool {
        if self.profile.pending_lan_trade.is_some() {
            if let Err(reason) = persist_pending_trade(&mut self.profile, None) {
                self.leave_lan(reason);
                return false;
            }
        }
        true
    }

    fn resolve_pending_trade(&mut self, trade_id: &str, committed: bool) {
        let Some(pending) = self.profile.pending_lan_trade.clone() else {
            return;
        };
        if pending.trade_id != trade_id
            || Some(&pending.host_id) != self.lan.peer_device_id.as_ref()
        {
            return;
        }
        if committed {
            match apply_local_trade_commit(
                &self.db,
                &mut self.profile,
                &pending.trade_id,
                &pending.sent,
                &pending.received,
                &pending.host_id,
            ) {
                Ok((received, sent)) => {
                    self.return_to_lobby(format!(
                        "Recovered trade. Sent {sent}, received {received}."
                    ));
                    self.pending_sfx.push("trade_complete".into());
                }
                Err(error) => self.leave_lan(error),
            }
        } else if self.clear_guest_prepare() {
            self.return_to_lobby("Previous trade cancelled. Your cards are unchanged.".into());
        }
    }

    fn finish_trade(&mut self) {
        let id = self.trade_ui.trade_id.clone();
        let result = apply_local_trade_commit(
            &self.db,
            &mut self.profile,
            &id,
            &self.trade_ui.my_offer_serials,
            &self.trade_ui.peer_offer_cards,
            self.lan.peer_device_id.as_deref().unwrap_or_default(),
        );
        match result {
            Ok((received, sent)) => {
                if self.lan.is_host
                    && self
                        .lan
                        .send(&NetMessage::TradeCommit { trade_id: id })
                        .is_err()
                {
                    self.leave_lan(
                        "Trade saved locally. Connection lost before notifying the guest.".into(),
                    );
                    return;
                }
                let deck = if self.profile.deck_status(&self.db).is_err() {
                    " Edit your deck before the next duel."
                } else {
                    ""
                };
                self.return_to_lobby(format!(
                    "Trade complete. Sent {sent}, received {received}.{deck}"
                ));
                self.pending_sfx.push("trade_complete".into());
            }
            Err(error) if self.lan.is_host => self.abort_trade(error),
            Err(error) => self.leave_lan(error),
        }
    }

    pub(super) fn abort_trade(&mut self, reason: String) {
        if self.send_lan(NetMessage::TradeAbort {
            trade_id: self.trade_ui.trade_id.clone(),
            reason: reason.clone(),
        }) && self.clear_guest_prepare()
        {
            self.return_to_lobby(reason);
        }
    }

    fn return_to_lobby(&mut self, message: String) {
        self.trade_ui = default();
        self.screen = AppScreen::LanLobby;
        self.lan_ui.status_banner = message;
        self.dirty = true;
    }
}

impl GameAppState {
    pub(super) fn render_trade_summary(&self, parent: &mut ChildBuilder) {
        let mut amounts = std::collections::BTreeMap::<String, (u32, u32)>::new();
        for card in self.my_offer() {
            amounts.entry(card.card_id).or_default().0 += 1;
        }
        for card in &self.trade_ui.peer_offer_cards {
            amounts.entry(card.card_id.clone()).or_default().1 += 1;
        }
        if amounts.is_empty() {
            return;
        }
        parent.spawn(Text::new(
            "Review the exchange. Select a card to inspect it.",
        ));
        parent
            .spawn(Node {
                flex_wrap: FlexWrap::Wrap,
                ..default()
            })
            .with_children(|row| {
                for (id, (give, receive)) in amounts {
                    let owned = self.profile.collection.owned_count(&id);
                    let after = owned.saturating_sub(give) + receive;
                    let name = self.db.get(&id).map_or(id.as_str(), |c| &c.name);
                    let label = format!(
                        "{name}   Give {give}   Receive {receive}   Owned {owned} -> {after}"
                    );
                    spawn_btn(
                        row,
                        &label,
                        UiAction::InspectCard(id),
                        Color::srgb(0.24, 0.36, 0.46),
                        false,
                    );
                }
            });
    }
}
