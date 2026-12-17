//! The canonical `DIVISION` of a blocked attacker's combat damage (CR 510.1c,
//! 702.19b), for `CanonSession`.
//!
//! The engine asks one amount per blocker, in block-pair order
//! (`assign::division` reads the pending ask). The contract (`canon.rs`
//! "Arrange, division and unless") poses one `ASSIGN` decision per point of
//! the attacker's damage, the recipient's ref in `b` and its owner flags in
//! `flags`, the options in ascending code order, purpose 0. The engine asks
//! the attackers of a damage step in its row order; the contract poses their
//! divisions the active player's first, then the defending player's (`canon.rs`
//! "Arrange, division and unless"; CR 510.1, 702.22j), ascending canonical
//! attacker ref within each player. So the first amount ask of a step poses
//! every point of every attacker with an open amount of either player
//! (`assign::open_step_divisions`) in that order,
//! and each ask (that one and the later ones, of any attacker) is answered
//! from the shares the points made. The plans live until the next decision
//! that is not a `Choose` (a damage step's asks come back to back).
//!
//! Trample design call. The recipients of a point are the attacker's live
//! blockers and, for a trampler whose attacked recipient is live (CR 702.19b,
//! 702.19c, 702.19d), that recipient (the player's seat ref, or the
//! planeswalker's or battle's object ref) as one more. A point may go to the
//! attacked recipient only when every blocker already holds its lethal from
//! the earlier points (CR 702.19b: lethal to all blockers before any to the
//! player); until then only the blockers are offered. Without trample the
//! whole total is split over the blockers with no lethal floor (CR 510.1c,
//! the current text has no damage assignment order). A point with one legal
//! option is elided (Grain Rule 3, counted, no `D`). The share the plan gives
//! a blocker is the engine's amount for it; the rest goes to the attacked
//! recipient, as the engine does. Trample over planeswalkers attacking a live
//! planeswalker (CR 702.19c: "once that planeswalker has been assigned lethal
//! damage, any remaining damage may be assigned as its controller chooses
//! among those blocking creatures, that planeswalker, and that planeswalker's
//! controller"): the planeswalker's controller is one more recipient, offered
//! once every blocker holds its lethal and the planeswalker holds its own (its
//! loyalty); the planeswalker's share is the engine's amount for it (the ask
//! after the blockers', or the first for an unblocked attacker), the rest goes
//! to its controller. A planeswalker that left combat (`Over::Controller`,
//! CR 702.19e) is the one recipient: the excess goes to that seat. More live
//! blockers than the engine's `DIVISION_MAX` cannot be posed: the game stops,
//! `unencodable "combat division over cap"`.
//! A share outside an ask's bounds stops the game, `unencodable`.

use gx_core::control::combat::assign::{self, DIVISION_MAX, Division, Over};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, owner_flag, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};
use crate::canon_state::CountingRng;
use gx_bench::transition::n4::St;

/// Plan layout in `combat_plans`, one block per attacker: the attacker's two
/// halves, then a share per blocker, then the planeswalker's share (CR
/// 702.19c).
const HEAD: usize = 2;

/// One attacker's block in `combat_plans`.
const BLOCK: usize = HEAD + DIVISION_MAX + 1;

/// The target of the trample excess, if any.
const fn excess_of(dv: &Division) -> Option<u32> {
    match dv.over {
        Over::None => None,
        Over::Recipient(t) | Over::Walker(t) | Over::Controller(t) => Some(t),
    }
}

/// The recipients a point may go to, as a bit per recipient (blockers in
/// order, then the attacked recipient as bit `n`, then a planeswalker's
/// controller as bit `n + 1`), given the shares so far: the attacked
/// recipient only once every blocker holds its lethal (CR 702.19b), the
/// controller only once the planeswalker holds its own (CR 702.19c).
pub(super) fn offered(dv: &Division, shares: &[u32; DIVISION_MAX + 2]) -> u32 {
    let mut mask = (1u32 << dv.n) - 1;
    if excess_of(dv).is_some() && (0..dv.n).all(|i| shares[i] >= dv.lethal[i]) {
        mask |= 1 << dv.n;
        if dv.walker.is_some_and(|w| shares[dv.n] >= w.lethal) {
            mask |= 2 << dv.n;
        }
    }
    mask
}

impl<P: Program> CanonSession<'_, P> {
    /// The pending combat damage amount `d` asks, read-only.
    fn combat_division(&mut self, d: &Decision) -> Option<Division> {
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).filter(|f| f.kind == FrameKind::Choose)?;
        assign::division(&mut cx, f)
    }

    /// Whether `d` poses a combat damage amount, the engine's default (an
    /// ask `assign::division` may not list).
    fn is_combat_amount(&mut self, d: &Decision) -> bool {
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        cx.frame(d.frame)
            .filter(|f| f.kind == FrameKind::Choose)
            .is_some_and(|f| assign::default_amount(&mut cx, f).is_some())
    }

    /// Whether `d` is a combat damage amount ask (CR 510.1c): one the
    /// division lists, or one past its cap (stopped in the handler).
    pub(super) fn is_combat_divide_ask(&mut self, d: &Decision) -> bool {
        d.kind == DecisionKind::Choose
            && d.topic == Topic::Plain
            && (self.combat_division(d).is_some() || self.is_combat_amount(d))
    }

    /// The block of `combat_plans` holding attacker `key`'s shares.
    fn combat_plan_of(&self, key: u32) -> Option<usize> {
        self.combat_plans
            .as_chunks::<BLOCK>()
            .0
            .iter()
            .position(|b| (u32::from(b[0]) | u32::from(b[1]) << 16) == key)
            .map(|j| j * BLOCK)
    }

    /// Answers one amount ask from the `DIVISION` points, posing every open
    /// attacker's first, in ascending canonical attacker ref, when the step's
    /// first amount is asked.
    pub(super) fn handle_combat_divide(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let Some(dv) = self.combat_division(&d) else {
            self.stop_with(ExceptionClass::Unencodable, "combat division over cap");
            return Ok(Outcome::Decision(d));
        };
        let key = dv.attacker;
        if self.combat_plan_of(key).is_none() {
            self.combat_plans.clear();
            if self.plan_step_divisions(&d, &dv).is_none() {
                return Ok(Outcome::Decision(d));
            }
        }
        let Some(base) = self.combat_plan_of(key) else {
            if !self.stopped {
                self.stop_with(ExceptionClass::Unencodable, "combat division not planned");
            }
            return Ok(Outcome::Decision(d));
        };
        // The planeswalker's amount is the ask past the blockers' (CR 702.19c).
        let at = if dv.current == dv.n {
            DIVISION_MAX
        } else {
            dv.current
        };
        let share = self.combat_plans.get(base + HEAD + at).copied();
        // The engine lists every amount from `lo` to `hi`, so the place is known
        // also where the list is longer than `buf`.
        let found = share.map(u32::from).and_then(|s| {
            let i = (s <= dv.hi).then(|| s.checked_sub(dv.lo))??;
            let i = usize::try_from(i).ok()?;
            buf[..n]
                .get(i)
                .is_none_or(|&c| decode(c) == Action::Choose { n: s })
                .then_some(i)
        });
        let Some(i) = found else {
            if !self.stopped {
                self.stop_with(ExceptionClass::Unencodable, "combat division not planned");
            }
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, i as u16)
    }

    /// The `ASSIGN` code of recipient `t`: a seat, or an object (a blocker, a
    /// planeswalker, a battle) by its ref and owner flags.
    fn assign_code(&mut self, t: u32) -> Option<u64> {
        if (t as usize) < self.seats {
            return Some(pack(act::ASSIGN, 0, seat_ref(t as u8), 0, 0));
        }
        let Some((r, owner)) = self
            .refs
            .ref_and_owner_of_objref(self.g, ObjRef::from_u32(t))
        else {
            self.stop_with(ExceptionClass::Unencodable, "combat recipient has no ref");
            return None;
        };
        Some(pack(act::ASSIGN, 0, r, 0, owner_flag(owner)))
    }

    /// Poses the points of every attacker of the step with an open amount
    /// (`asked` among them) and stores each one's shares: the active player's
    /// divisions first, then the defending player's (CR 510.1; banding moves
    /// an attacker's to the defending player, 702.22j), attacker by attacker
    /// in ascending canonical ref within each player.
    fn plan_step_divisions(&mut self, d: &Decision, asked: &Division) -> Option<()> {
        let mut all: Vec<Division> = Vec::new();
        {
            let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
            if let Some(f) = cx.frame(d.frame) {
                assign::open_step_divisions(&mut cx, f, |dv| all.push(dv));
            }
        }
        if !all.iter().any(|dv| dv.attacker == asked.attacker) {
            all.push(*asked);
        }
        let mut keyed = Vec::with_capacity(all.len());
        for dv in all {
            let Some(r) = self
                .refs
                .ref_of_objref(self.g, ObjRef::from_u32(dv.attacker))
            else {
                self.stop_with(ExceptionClass::Unencodable, "combat attacker has no ref");
                return None;
            };
            keyed.push((r, dv));
        }
        let active = gx_core::control::step::active(self.g);
        keyed.sort_by_key(|&(r, dv)| (dv.assigner != active, r));
        for (_, dv) in &keyed {
            self.plan_combat_division(dv)?;
        }
        Some(())
    }

    /// Poses every point of the attacker's damage and stores the shares.
    fn plan_combat_division(&mut self, dv: &Division) -> Option<()> {
        let mut codes = [0u64; DIVISION_MAX + 2];
        for (slot, &b) in codes.iter_mut().zip(&dv.blockers[..dv.n]) {
            *slot = self.assign_code(b)?;
        }
        if let Some(t) = excess_of(dv) {
            codes[dv.n] = self.assign_code(t)?;
        }
        let extra = usize::from(dv.walker.is_some());
        if let Some(w) = dv.walker {
            codes[dv.n + 1] = self.assign_code(w.controller)?;
        }
        let mut shares = [0u32; DIVISION_MAX + 2];
        for _ in 0..dv.total {
            let mask = offered(dv, &shares);
            self.cands.clear();
            for (i, &code) in codes.iter().enumerate().take(dv.n + 1 + extra) {
                if mask >> i & 1 == 1 {
                    self.cands.push(Cand {
                        code,
                        native_idx: i as u16,
                        native_code: 0,
                    });
                }
            }
            let ch = self.pose_canon(dv.assigner, kind::DIVISION, 0)?;
            shares[usize::from(ch.native_idx)] += 1;
        }
        self.combat_plans.push(dv.attacker as u16);
        self.combat_plans.push((dv.attacker >> 16) as u16);
        self.combat_plans
            .extend(shares[..DIVISION_MAX].iter().map(|&s| s as u16));
        // Past the blockers' shares: the planeswalker's (bit `n`).
        self.combat_plans.push(shares[dv.n] as u16);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dv(n: usize, lethal: [u32; 2], over: Over) -> Division {
        let mut l = [0; DIVISION_MAX];
        l[..2].copy_from_slice(&lethal);
        Division {
            attacker: 1,
            total: 6,
            n,
            blockers: [0; DIVISION_MAX],
            lethal: l,
            chosen: [None; DIVISION_MAX],
            current: 0,
            lo: 0,
            hi: 6,
            assigner: 0,
            over,
            walker: None,
        }
    }

    /// CR 702.19b: the attacked recipient is offered only when every blocker
    /// holds its lethal.
    #[test]
    fn the_attacked_recipient_waits_for_every_blockers_lethal() {
        let t = dv(2, [2, 3], Over::Recipient(1));
        let at = |a, b| {
            let mut s = [0; DIVISION_MAX + 2];
            (s[0], s[1]) = (a, b);
            offered(&t, &s)
        };
        assert_eq!(at(0, 0), 0b011);
        assert_eq!(at(2, 2), 0b011, "the second blocker is one short");
        assert_eq!(at(2, 3), 0b111);
        assert_eq!(at(9, 3), 0b111);
    }

    /// CR 702.19c: a planeswalker's controller is offered only once the
    /// blocker holds its lethal and the planeswalker its loyalty.
    #[test]
    fn the_controller_waits_for_the_planeswalkers_lethal() {
        use gx_core::control::combat::assign::WalkerSplit;
        let mut t = dv(1, [2, 0], Over::Walker(7));
        t.walker = Some(WalkerSplit {
            controller: 1,
            lethal: 3,
            chosen: None,
        });
        let at = |blocker, walker| {
            let mut s = [0; DIVISION_MAX + 2];
            (s[0], s[1]) = (blocker, walker);
            offered(&t, &s)
        };
        assert_eq!(at(1, 0), 0b001, "the blocker is short");
        assert_eq!(at(2, 2), 0b011, "the planeswalker is short");
        assert_eq!(at(2, 3), 0b111);
    }

    /// CR 510.1c: with no trample excess, only the blockers are offered.
    #[test]
    fn no_excess_means_blockers_only() {
        let t = dv(2, [0, 0], Over::None);
        assert_eq!(offered(&t, &[5; DIVISION_MAX + 2]), 0b011);
    }
}
