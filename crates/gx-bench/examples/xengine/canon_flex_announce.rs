//! The hybrid and Phyrexian announce (`CanonSession::handle_choose`'s flex
//! branch): the split is settled by the payment, not by the policy
//! (D13, XPAY2b; design `xpar-payment-design-1204.md` §4.3 step 5).
//!
//! Split out of `canon_decisions.rs` to keep that file inside its line budget.

use std::mem::offset_of;

use gx_core::control::{Decision, FrameKind, FrameRef, Topic, activate, cast};
use gx_core::legal::operand::{Action, decode};
use gx_core::marks::routine::COST_KEY;
use gx_oracle::canon::{act, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_prog::spell::{self, FlexPip, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

/// Maximum flex pips in one cast or activation frame (`cast::flex`, `activate::flex`).
const MAX_FLEX: usize = 8;
/// `CostPlan.x` offset inside `CastFrame::plan` (`05-cost-plan.toml`).
const PLAN_X: usize = 14;
/// `CostPlan.legs[2]` (announced flex-pip cursor) offset inside `CastFrame::plan`.
const PLAN_FLEX_IDX: usize = 24;
/// `CostPlan.legs[3]` low byte (`activate::xcost::DONE_AT`) offset inside `CastFrame::plan`.
const PLAN_X_DONE: usize = 25;

/// The flex-pip sequence and base cost of a pending `Cast` or `Activate`
/// announce frame.
struct FlexTarget {
    key: u32,
    base: [u8; 8],
    pips: [FlexPip; MAX_FLEX],
    len: usize,
    reset: bool,
}

impl<P: Program> CanonSession<'_, P> {
    /// The pending hybrid or Phyrexian pip of a cast or activation (CR 601.2b,
    /// 602.2b, 107.4e, 107.4f), answered by the payment rather than by the
    /// policy.
    ///
    /// A leader answers the first option the listing offers, and the `M` record
    /// it writes carries the locked cost that split gives. A follower answers
    /// the split that cost implies: the first option whose pips fit inside the
    /// leader's per-type counts, so a pip the leader paid with life (CR 107.4f)
    /// is the only one left when its colour is not in the cost. No option
    /// fitting at all is `X follow cost` (design §4.3 step 5).
    ///
    /// `None` when this is not a flex announce (a mode, X, kick or gift ask):
    /// the ordinary path runs.
    pub(super) fn flex_announce(
        &mut self,
        d: &Decision,
        codes: &[u32],
        purpose: u64,
    ) -> Option<Result<u16, String>> {
        if d.topic != Topic::Announce {
            return None;
        }
        let f = self.frame_ref(d.frame)?;
        let target = self.flex_target(f)?;
        let pips = &target.pips[..target.len];
        if target.reset {
            self.follow.flex_restart();
        }
        let mut idx = usize::from(self.follow.flex_next(d.frame, target.key, target.base));
        if idx >= pips.len() {
            // Every pip of the last flex cast or activation is settled, so this
            // ask is a later one on the same frame slot: start its pips over.
            self.follow.flex_restart();
            idx = usize::from(self.follow.flex_next(d.frame, target.key, target.base));
        }
        let pip = *pips.get(idx)?;
        let opts = pip.options();
        if codes.len() > usize::from(opts)
            || codes
                .iter()
                .any(|&c| !matches!(decode(c), Action::Choose { n } if n < u32::from(opts)))
        {
            return None;
        }
        // Only the ways the caster or activator can pay are listed (one way is
        // listed alone), so each side picks among the listed options, never
        // `0..opts`.
        let listed = |o: u8| {
            codes
                .iter()
                .any(|&c| matches!(decode(c), Action::Choose { n } if n == u32::from(o)))
        };
        let opt = if self.follow.on() {
            let want_purpose = match self.follow.purpose_at(d.frame) {
                0 => purpose,
                p => p,
            };
            let Some(want) = self
                .follow
                .cost_for(self.out.game_idx, d.seat, want_purpose)
            else {
                return Some(Err(format!("no-script p{want_purpose:016x}")));
            };
            let acc = self.follow.flex_pips();
            let mut picked = None;
            for opt in (0..opts).filter(|&o| listed(o)) {
                let mut pips = acc;
                let mut life = 0u16;
                pip.apply(opt, &mut pips, &mut life);
                if pips.iter().zip(want.iter()).all(|(&a, &b)| a <= b) {
                    picked = Some(opt);
                    break;
                }
            }
            match picked {
                Some(o) => o,
                None => return Some(Err("cost flex-split".to_owned())),
            }
        } else {
            // CR 107.4e, grain rule 2: the first listed way that a set without a
            // source sacrificing itself pays, else the first listed way.
            let acc = self.follow.flex_pips();
            let mut lean = None;
            for opt in (0..opts).filter(|&o| listed(o)) {
                let mut pips = acc;
                let mut life = 0u16;
                pip.apply(opt, &mut pips, &mut life);
                if self.lean_pays(d, pips) {
                    lean = Some(opt);
                    break;
                }
            }
            lean.or_else(|| (0..opts).find(|&o| listed(o)))?
        };
        self.follow.flex_take(pip, opt);
        let i = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if n == u32::from(opt)))?;
        Some(Ok(i as u16))
    }

    fn flex_target(&mut self, f: FrameRef) -> Option<FlexTarget> {
        match f.kind {
            FrameKind::Cast if f.pc == cast::stage::ANNOUNCE => self.cast_flex_target(f),
            FrameKind::Activate if f.pc == activate::stage::ANNOUNCE => {
                self.activate_flex_target(f)
            }
            _ => None,
        }
    }

    fn cast_flex_target(&mut self, f: FrameRef) -> Option<FlexTarget> {
        let (part, frame_idx) = {
            let r = EmitStore::regions(self.g);
            let at = usize::from(f.at);
            (
                *r.frames.get(at + offset_of!(CastFrame, part))?,
                *r.frames
                    .get(at + offset_of!(CastFrame, plan) + PLAN_FLEX_IDX)?,
            )
        };
        if !self.book.has_flex_pips() {
            return None;
        }
        let (card, face, base) = self.cast_face(f)?;
        let spell = self.book.spell(card, face)?;
        let kicked =
            self.book.has_casting() && self.book.casting(card, face).iter().any(|c| c.is_kick());
        // The kicker, the mode and X are announced first; `part` counts them
        // (`cast::announce`: 1 kickers done, 2 mode chosen, 3 X chosen).
        let first = (kicked && part < 1) || (spell.modes > 0 && part < 2);
        if first || (spell.x != 0 && part < 3) || spell.gift {
            return None;
        }
        let slice = self.book.flex_pips(card, face);
        if slice.is_empty() {
            return None;
        }
        let mut pips = [FlexPip::hybrid(0, 0); MAX_FLEX];
        let len = slice.len().min(MAX_FLEX);
        pips[..len].copy_from_slice(&slice[..len]);
        Some(FlexTarget {
            key: u32::from(card) << 8 | u32::from(face),
            base,
            pips,
            len,
            reset: frame_idx == 0,
        })
    }

    fn activate_flex_target(&mut self, f: FrameRef) -> Option<FlexTarget> {
        let (flags, routine, x_val, frame_idx, x_done) = {
            let r = EmitStore::regions(self.g);
            let at = usize::from(f.at);
            let flags = *r.frames.get(at + offset_of!(CastFrame, flags))?;
            let ab_off = at + offset_of!(CastFrame, ability);
            let ab_b = r.frames.get(ab_off..ab_off + 2)?;
            let routine = u16::from_le_bytes([ab_b[0], ab_b[1]]);
            let plan_off = at + offset_of!(CastFrame, plan);
            let x_b = r.frames.get(plan_off + PLAN_X..plan_off + PLAN_X + 2)?;
            let x_val = u16::from_le_bytes([x_b[0], x_b[1]]);
            let frame_idx = *r.frames.get(plan_off + PLAN_FLEX_IDX)?;
            let x_done = *r.frames.get(plan_off + PLAN_X_DONE)?;
            (flags, routine, x_val, frame_idx, x_done)
        };
        let cost_only = flags & activate::flag::COST_ONLY != 0;
        if cost_only && routine == COST_KEY {
            return self.turn_up_flex_target(f, frame_idx);
        }
        // A payment a resolving ability asks for (extort; CR 118.13b) is settled the same way.
        let ab = match cost_only {
            true => self.book.cost_ability(routine)?,
            false => self.book.ability_by_routine(routine)?,
        };
        // CR 602.2b, 601.2b: X is announced before hybrid/Phyrexian symbols;
        // while X is pending, leave the ask to the ordinary NUMBER path.
        let x_leg = ab
            .costs
            .iter()
            .find(|l| l.kind == leg::X_MANA)
            .map_or(0, |l| l.n);
        let (x_count, x_at) = (spell::x_symbols(x_leg), spell::x_place(x_leg));
        let loyalty_x = ab
            .costs
            .iter()
            .any(|l| l.kind == spell_legs::LOYALTY_REMOVE_X);
        if (x_count > 0 || loyalty_x) && x_done == 0 {
            return None;
        }
        let mut base = ab.cost;
        if x_count > 0 && x_val > 0 {
            let add = u16::from(x_count).saturating_mul(x_val);
            base[x_at] = u8::try_from(u16::from(base[x_at]) + add).unwrap_or(u8::MAX);
        }
        let (pips, len) = leg_pips(ab.costs)?;
        Some(FlexTarget {
            key: (1u32 << 31) | u32::from(routine),
            base,
            pips,
            len,
            reset: frame_idx == 0,
        })
    }

    /// The symbols of the morph or disguise cost a permanent is being turned
    /// face up for (CR 116.2b, 702.37e, 702.168d): a special action's payment
    /// settles them as an activation's does.
    fn turn_up_flex_target(&mut self, f: FrameRef, frame_idx: u8) -> Option<FlexTarget> {
        let card = self.frame_card(f)?.0;
        let (pips, len) = leg_pips(self.book.morph_flex(card))?;
        Some(FlexTarget {
            key: (1u32 << 30) | u32::from(card),
            base: self.book.morph_cost(card)?,
            pips,
            len,
            reset: frame_idx == 0,
        })
    }

    /// The gift promise of a cast (CR 601.2b, 702.174a): `CHOOSE 0` promises
    /// nothing and `CHOOSE seat + 1` promises that opponent. The reference
    /// engine poses the same list as a decline and one option per opponent, so
    /// both sides encode it as DECLINE and one TARGET of the opponent's seat.
    pub(super) fn encode_gift(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n: 0 } => pack(act::DECLINE, 0, 0, 0, 0),
                Action::Choose { n } if (1..=8).contains(&n) => {
                    pack(act::TARGET, 0, seat_ref(n as u8 - 1), 0, 0)
                }
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "non-seat in the gift ask");
                    return None;
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    /// The card, face and printed cost of the cast frame `f` (CR 601.2a).
    pub(super) fn cast_face(&mut self, f: FrameRef) -> Option<(u16, u8, [u8; 8])> {
        let (card, face) = self.frame_card(f)?;
        let sp = self.book.spell(card, face)?;
        Some((card, face, sp.cost))
    }

    /// The card and face of the object frame `f` is about.
    fn frame_card(&mut self, f: FrameRef) -> Option<(u16, u8)> {
        let r = EmitStore::regions(self.g);
        let at = usize::from(f.at);
        let off = at + offset_of!(CastFrame, obj);
        let ob = r.frames.get(off..off + 4)?;
        let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
        let sl = r.slots.get(usize::from(o.slot))?;
        Some((sl.card, sl.face))
    }
}

/// The hybrid and Phyrexian symbols among `legs`, in printed order; `None`
/// when there are none.
fn leg_pips(legs: &[Leg]) -> Option<([FlexPip; MAX_FLEX], usize)> {
    let mut pips = [FlexPip::hybrid(0, 0); MAX_FLEX];
    let mut len = 0;
    for (p, l) in pips
        .iter_mut()
        .zip(legs.iter().filter(|l| l.kind == leg::FLEX_PIP))
    {
        *p = FlexPip::unpack(l.n);
        len += 1;
    }
    (len > 0).then_some((pips, len))
}

#[cfg(test)]
#[path = "canon_flex_announce_tests.rs"]
mod tests;
