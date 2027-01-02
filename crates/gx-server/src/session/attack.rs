//! `gx-server::session::attack`: how a seat declares attackers when any candidate's place would
//! tell its slot (CR 508.1a, 400.2, 406.3).
//!
//! `gx-core`'s `DeclareAttackers` frame advances a monotonic slot cursor after each single-step
//! `Attack` answer, so offering options in told order and forwarding one answer at a time would
//! skip lower-slot drawn attackers whenever a higher-slot attacker is picked first. Instead, when
//! at least two attackers are offered and any of them is `apart` (hidden or has a drawn number),
//! the session lists options in told order, buffers each attacker pick in `self.attacks`, and
//! replays the complete set into `gx-core` in engine slot order (`Posed::declaration_order`) once
//! the seat chooses `Done` or no attackers remain.
//!
//! Like `session::divide`, the record holds only the engine's answers in engine slot order; a game
//! resumed in the middle of an uncommitted buffered declaration starts that declaration anew.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::DecisionKind;
use gx_core::legal::operand::{self as legal_operand, Action};
use gx_core::legal::{class, code};
use gx_view::ce::part::Program;

use super::{Posed, Refusal, Session, State};
use crate::record;
use crate::view;

impl<P: Program> Session<P> {
    /// Whether the posed decision is a `DeclareAttackers` question whose picks the session buffers
    /// in told order before mapping back to engine slot order.
    pub(super) fn attacking(&mut self) -> bool {
        let State::Posed(p) = &self.state else {
            return false;
        };
        if p.decision.kind != DecisionKind::DeclareAttackers {
            return false;
        }
        if !self.attacks.is_empty() {
            return true;
        }
        let (seat, codes) = (p.decision.answerer, p.codes.clone());
        view::has_apart_attacker(&mut self.g, &self.nums, seat, &codes)
    }

    /// The legal remaining options of posed `DeclareAttackers` decision `p` given already-chosen
    /// engine attack codes `chosen`.
    pub(super) fn remaining_attacks(&mut self, p: &Posed, chosen: &[u32]) -> Vec<u32> {
        if chosen.is_empty() {
            return p.codes.clone();
        }
        let taken: Vec<u16> = chosen
            .iter()
            .filter_map(|&c| match legal_operand::decode(c) {
                Action::Attack { slot, .. } => Some(slot),
                _ => None,
            })
            .collect();
        let filtered: Vec<u32> = p
            .codes
            .iter()
            .copied()
            .filter(|&c| match legal_operand::decode(c) {
                Action::Attack { slot, .. } => !taken.contains(&slot),
                _ => true,
            })
            .collect();
        if !self.prog.has_combat_checks() {
            return filtered;
        }
        let seat = p.decision.answerer;
        filtered
            .into_iter()
            .filter(|&cand| self.attack_option_legal(seat, p, chosen, cand))
            .collect()
    }

    /// Checks via a rollback snapshot whether `cand` (`Attack` or `Done`) is a legal extension of
    /// `chosen` under combat requirements/restrictions (`has_combat_checks`).
    fn attack_option_legal(&mut self, seat: u8, p: &Posed, chosen: &[u32], cand: u32) -> bool {
        let is_done = matches!(legal_operand::decode(cand), Action::Done);
        let mut trial = chosen.to_vec();
        if !is_done {
            trial.push(cand);
        }
        let Ok(ordered) = p.declaration_order(seat, &trial) else {
            return false;
        };
        let snap = self.snap();
        let mut ok = true;
        for &id in &ordered {
            if self
                .apply_one(seat, DecisionKind::DeclareAttackers, id)
                .is_err()
            {
                ok = false;
                break;
            }
        }
        if ok
            && is_done
            && self.posed().is_some_and(|now| {
                now.decision.answerer == seat && now.decision.kind == DecisionKind::DeclareAttackers
            })
            && self
                .apply_one(seat, DecisionKind::DeclareAttackers, cand)
                .is_err()
        {
            ok = false;
        }
        self.restore(snap);
        ok
    }

    /// The posed decision `p` with already-buffered attackers removed when buffering is active.
    pub(super) fn as_attacking(&mut self, p: &Posed) -> Posed {
        if !self.attacking() || self.attacks.is_empty() {
            return p.clone();
        }
        let mut out = p.clone();
        let chosen = self.attacks.clone();
        out.codes = self.remaining_attacks(p, &chosen);
        out
    }

    /// Applies a chain of answer groups to a buffered `DeclareAttackers` decision atomically:
    /// any refusal restores the session from one snapshot (no tag advance, no buffered attacker
    /// left behind, and no decision line emitted).
    pub(super) fn answer_attack_chain(
        &mut self,
        seat: u8,
        groups: &[Vec<u32>],
        told: bool,
    ) -> Result<usize, Refusal> {
        let snap = self.snap();
        let mut applied = 0;
        let mut flushed = false;
        for sent in groups {
            if applied > 0 && !self.attacking() {
                break;
            }
            match self.answer_attack_step(seat, sent, told) {
                Ok(done) => {
                    applied += 1;
                    if done {
                        flushed = true;
                        break;
                    }
                }
                Err(e) => {
                    self.restore(snap);
                    return Err(e);
                }
            }
        }
        if !flushed {
            self.pose_again();
        }
        Ok(applied)
    }

    /// Applies one answer group `sent` to a buffered `DeclareAttackers` decision without emitting
    /// a `pose_again` line; returns `Ok(true)` if the declaration flushed to `gx-core` and
    /// published, or `Ok(false)` if it remains buffered.
    fn answer_attack_step(&mut self, seat: u8, sent: &[u32], told: bool) -> Result<bool, Refusal> {
        let State::Posed(base) = &self.state else {
            return Err(Refusal::Over);
        };
        let base = base.clone();
        let prev = self.attacks.clone();
        let avail = self.remaining_attacks(&base, &prev);
        let view_posed = Posed {
            codes: avail.clone(),
            ..base.clone()
        };
        let mut chosen = prev;
        let mut saw_done = false;
        let mut added_slots = Vec::new();
        for &id in sent {
            let resolved = if told {
                view::code_of(&mut self.g, &self.nums, seat, &view_posed, id)
            } else {
                avail.contains(&id).then_some(id)
            }
            .ok_or(Refusal::NotListed { id })?;
            match legal_operand::decode(resolved) {
                Action::Done => saw_done = true,
                Action::Attack { slot, .. } => {
                    if added_slots.contains(&slot) {
                        return Err(Refusal::NotListed { id });
                    }
                    added_slots.push(slot);
                    chosen.push(resolved);
                }
                _ => return Err(Refusal::NotListed { id }),
            }
        }
        let more_attackers = !saw_done
            && self
                .remaining_attacks(&base, &chosen)
                .iter()
                .any(|&c| matches!(legal_operand::decode(c), Action::Attack { .. }));
        if more_attackers {
            self.attacks = chosen;
            if let Some(n) = self.asked.get_mut(usize::from(seat)) {
                *n += 1;
            }
            return Ok(false);
        }
        let ordered = base
            .declaration_order(seat, &chosen)
            .map_err(|id| Refusal::NotListed { id })?;
        let snap = self.snap();
        let mut rows = Vec::with_capacity(ordered.len() + 1);
        for &id in &ordered {
            if let Err(e) = self.apply_one(seat, DecisionKind::DeclareAttackers, id) {
                self.restore(snap);
                return Err(e);
            }
            rows.push(record::Row::answer(id, self.log.hash));
        }
        if self.posed().is_some_and(|now| {
            now.decision.answerer == seat && now.decision.kind == DecisionKind::DeclareAttackers
        }) {
            let done = code(class::DONE, 0);
            if let Err(e) = self.apply_one(seat, DecisionKind::DeclareAttackers, done) {
                self.restore(snap);
                return Err(e);
            }
            rows.push(record::Row::answer(done, self.log.hash));
        }
        self.close(snap, rows)?;
        Ok(true)
    }
}
