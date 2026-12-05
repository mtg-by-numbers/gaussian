//! The canonical `DIVISION` of a blocked attacker's combat damage (CR 510.1c,
//! 702.19b), for `CanonSession`.
//!
//! The engine asks one amount per blocker, in block-pair order
//! (`assign::division` reads the pending ask). The contract (`canon.rs`
//! "Arrange, division and unless") poses one `ASSIGN` decision per point of
//! the attacker's damage, the recipient's ref in `b` and its owner flags in
//! `flags`, the options in ascending code order, purpose 0. The first amount
//! ask of an attacker poses every point; each ask (that one and the later
//! ones) is answered from the shares the points made.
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
//! recipient, as the engine does. Residue: a trampler with trample over
//! planeswalkers attacking a live planeswalker takes the points as the
//! walker's; the engine then splits them between the walker (up to its
//! loyalty) and its controller (CR 702.19c), which the seat cannot choose.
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

/// Plan layout in `divide_plan`: the attacker's two halves, then a share per
/// blocker. Its length differs from a divided cast's plan, so neither reads
/// the other's.
const HEAD: usize = 2;

/// The target of the trample excess, if any.
const fn excess_of(dv: &Division) -> Option<u32> {
    match dv.over {
        Over::None => None,
        Over::Recipient(t) | Over::Walker(t) | Over::Controller(t) => Some(t),
    }
}

/// The recipients a point may go to, as a bit per recipient (blockers in
/// order, then the attacked recipient as bit `n`), given the shares so far:
/// the attacked recipient only once every blocker holds its lethal (CR 702.19b).
pub(super) fn offered(dv: &Division, shares: &[u32; DIVISION_MAX + 1]) -> u32 {
    let mut mask = (1u32 << dv.n) - 1;
    if excess_of(dv).is_some() && (0..dv.n).all(|i| shares[i] >= dv.lethal[i]) {
        mask |= 1 << dv.n;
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

    /// Whether `d` is a combat damage amount ask (CR 510.1c).
    pub(super) fn is_combat_divide_ask(&mut self, d: &Decision) -> bool {
        d.kind == DecisionKind::Choose
            && d.topic == Topic::Plain
            && self.combat_division(d).is_some()
    }

    /// Answers one amount ask from the `DIVISION` points, posing them first
    /// when the attacker's first amount is asked.
    pub(super) fn handle_combat_divide(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let Some(dv) = self.combat_division(&d) else {
            self.stop_with(ExceptionClass::Unencodable, "combat division not planned");
            return Ok(Outcome::Decision(d));
        };
        let key = dv.attacker;
        let fresh = dv.current == 0
            || self.divide_plan.len() != HEAD + DIVISION_MAX
            || (u32::from(self.divide_plan[0]) | u32::from(self.divide_plan[1]) << 16) != key;
        if fresh && self.plan_combat_division(&d, &dv).is_none() {
            return Ok(Outcome::Decision(d));
        }
        let share = self.divide_plan.get(HEAD + dv.current).copied();
        let found = share.and_then(|s| {
            buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Choose { n } if n == u32::from(s)))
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

    /// Poses every point of the attacker's damage and stores the shares.
    fn plan_combat_division(&mut self, d: &Decision, dv: &Division) -> Option<()> {
        let mut codes = [0u64; DIVISION_MAX + 1];
        for (slot, &b) in codes.iter_mut().zip(&dv.blockers[..dv.n]) {
            *slot = self.assign_code(b)?;
        }
        if let Some(t) = excess_of(dv) {
            codes[dv.n] = self.assign_code(t)?;
        }
        let mut shares = [0u32; DIVISION_MAX + 1];
        for _ in 0..dv.total {
            let mask = offered(dv, &shares);
            self.cands.clear();
            for (i, &code) in codes.iter().enumerate().take(dv.n + 1) {
                if mask >> i & 1 == 1 {
                    self.cands.push(Cand {
                        code,
                        native_idx: i as u16,
                        native_code: 0,
                    });
                }
            }
            let ch = self.pose_canon(d.answerer, kind::DIVISION, 0)?;
            shares[usize::from(ch.native_idx)] += 1;
        }
        self.divide_plan.clear();
        self.divide_plan.push(dv.attacker as u16);
        self.divide_plan.push((dv.attacker >> 16) as u16);
        self.divide_plan
            .extend(shares[..DIVISION_MAX].iter().map(|&s| s as u16));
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
            over,
        }
    }

    /// CR 702.19b: the attacked recipient is offered only when every blocker
    /// holds its lethal.
    #[test]
    fn the_attacked_recipient_waits_for_every_blockers_lethal() {
        let t = dv(2, [2, 3], Over::Recipient(1));
        let at = |a, b| {
            let mut s = [0; DIVISION_MAX + 1];
            (s[0], s[1]) = (a, b);
            offered(&t, &s)
        };
        assert_eq!(at(0, 0), 0b011);
        assert_eq!(at(2, 2), 0b011, "the second blocker is one short");
        assert_eq!(at(2, 3), 0b111);
        assert_eq!(at(9, 3), 0b111);
    }

    /// CR 510.1c: with no trample excess, only the blockers are offered.
    #[test]
    fn no_excess_means_blockers_only() {
        let t = dv(2, [0, 0], Over::None);
        assert_eq!(offered(&t, &[5; DIVISION_MAX + 1]), 0b011);
    }
}
