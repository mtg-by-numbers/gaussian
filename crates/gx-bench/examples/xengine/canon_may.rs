//! "You may pay" in a resolving spell, and the single kicker ask, for
//! `CanonSession` (split out of `canon_decisions.rs`, which is at its line
//! budget).
//!
//! The contract is gorge's canonical form, taken from its decision sequence:
//!
//! * A payment a resolving spell offers ("you may discard a card; if you do,
//!   ...") is an `UnlessCost$` ask in gorge, posed as a `KModes` ask: MODE 0
//!   pays, MODE 1 declines. gaussian's ask is a plain `PAY` `Choose` of YES /
//!   NO (`choose::kind::PAY`, no `choose::UNLESS` bit; the `UNLESS` ones are
//!   `UNLESS` decisions, `canon_unless.rs`), so the spell's own pay ask is
//!   encoded as MODE 0 (yes) and MODE 1 (no). A triggered or activated
//!   ability's pay ask stays YES / NO: gorge poses those as trigger-cost asks.
//! * Gorge offers a kicked cast as a second cast option; it is the plain
//!   cast's code with `FLAG_KICKED` (`canon_kick.rs`), so a kicker is never a
//!   canonical decision. The adapter answers gaussian's kicker ask itself,
//!   "yes" when the leader chose the kicked cast and "no" otherwise, and poses
//!   nothing (CR 601.2b, 702.33a).
//! * A required additional cost paid one way of several ("sacrifice a creature
//!   or pay {3}{B}", CR 601.2b, 118.8) is no canonical decision in gorge: its
//!   follower settles the way from the mana the cast's payment floated
//!   (`altAddCost`, `canon_shape.go`), so the way is part of the payment, as a
//!   hybrid pip's is (`canon_flex_announce.rs`). The adapter answers
//!   gaussian's ask itself and poses nothing: a leader takes the first way
//!   listed that is no mana; a follower takes the mana when the leader's locked
//!   cost holds it.
//! * A pick every candidate of which must be taken ("each player sacrifices
//!   thirteen creatures" with two on the battlefield) has one outcome, so it is
//!   elided like a one-option decision (grain rule 3): gorge asks nothing there.

use std::mem::offset_of;

use gx_compile::routine::pay::{PAY_PHASE, PAY_UNLESS};
use gx_core::control::{Decision, FrameKind, Outcome, Topic, cast, choose, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, pack};
use gx_oracle::trace::ExceptionClass;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::super::kick;
use super::{Cand, CanonSession};

/// The cast frame's cost-plan `addl` word (05-cost-plan.toml, `gx-core`'s private `cast::ADDL_AT`).
const ADDL_AT: usize = offset_of!(CastFrame, plan) + 18;

impl<P: Program> CanonSession<'_, P> {
    /// Whether `d` is a resolving spell's two-way optional cost (`OneOf`: two
    /// plain `PAY_COST` asks writing to the same register, `spell-pay-as-mode`).
    /// A single optional payment on a resolving spell ("may pay [cost]. If the
    /// player does, ...") stays `YES` / `NO` (CR 608.2d, `canon.rs`).
    pub(super) fn is_spell_pay_ask(&mut self, d: &Decision) -> bool {
        let r = EmitStore::regions(self.g);
        let Some(f) = frame_at(r.frames, r.control.used, d.frame) else {
            return false;
        };
        if f.kind != FrameKind::Choose {
            return false;
        }
        let at = usize::from(f.at);
        let ck = r.frames.get(at + offset_of!(FrameChoose, ckind)).copied();
        let plain = ck.is_some_and(|c| c & 0x0f == choose::kind::PAY && c & choose::UNLESS == 0);
        let Some(&reg) = r.frames.get(at + offset_of!(FrameChoose, reg)) else {
            return false;
        };
        // A stack object with no source is a spell; an ability names its source.
        let routine = plain
            .then(|| {
                zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
                    .first()
                    .and_then(|&sl| r.slots.get(usize::from(sl)))
                    .filter(|s| s.stack_source == 0)
                    .map(|s| s.stack_ability)
            })
            .flatten();
        let Some(sp) = routine.and_then(|id| self.book.spell_by_routine(id)) else {
            return false;
        };
        let asks = sp
            .ops
            .iter()
            .filter_map(|&w| Instr::decode(w).ok())
            .filter(|i| {
                i.op == Opcode::PayCost
                    && matches!(i.args[0], Arg::Reg(r) if r == reg)
                    && matches!(i.args[1], Arg::Imm(ix) if ix & (PAY_PHASE | PAY_UNLESS) == 0)
            })
            .count();
        asks >= 2
    }

    /// Whether `d` is a fixed-object optional sacrifice payment with no
    /// consequence on declining (`choose::fixed_pay == Some(false)`, CR 608.2d).
    pub(super) fn is_fixed_pay_may(&mut self, d: &Decision) -> bool {
        let r = EmitStore::regions(self.g);
        choose::fixed_pay(r.frames, r.control.used, r.slots.len(), d.frame) == Some(false)
    }

    /// Fills the candidate scratch for a spell's pay ask: MODE 0 for yes (pay),
    /// MODE 1 for no (decline), as gorge's `unless_pay` ask lists them.
    pub(super) fn encode_spell_pay(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let v = match decode(c) {
                Action::Mana { .. } => continue,
                Action::Choose { n: 1 } => 0,
                Action::Choose { n: 0 } => 1,
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected pay ask code");
                    return None;
                }
            };
            self.cands.push(Cand {
                code: pack(act::MODE, 0, 0, v, 0),
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    /// The listing position of the answer to a single kicker's ask, which the
    /// adapter gives itself (see the module comment): "yes" when the cast the
    /// leader chose is the kicked one, "no" otherwise; `None` for any other
    /// decision.
    pub(super) fn kick_answer(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        let (no_offered, yes_offered) = kick::ask_shape(self.g, d, codes)?;
        let f = self.frame_ref(d.frame)?;
        if !self.book.has_casting() {
            return None;
        }
        let (card, face, _) = self.cast_face(f)?;
        if !self.book.casting(card, face).iter().any(|c| c.kicker()) {
            return None;
        }
        let want = (std::mem::take(&mut self.kick.cast) || !no_offered) && yes_offered;
        codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if (n != 0) == want))
            .map(|i| i as u16)
    }

    /// The listing position of the answer to a required additional cost paid
    /// one way of several (CR 601.2b, 118.8), which the adapter gives itself (see
    /// the module comment): `CHOOSE` the way's number, in printed order.
    /// `None` for any other decision.
    pub(super) fn cost_choice_answer(
        &mut self,
        d: &Decision,
        codes: &[u32],
        purpose: u64,
    ) -> Option<u16> {
        if d.topic != Topic::Announce || !self.book.has_casting() {
            return None;
        }
        let f = self.frame_ref(d.frame)?;
        if f.kind != FrameKind::Cast || f.pc != cast::stage::ANNOUNCE {
            return None;
        }
        let (part, flags, addl) = {
            let r = EmitStore::regions(self.g);
            let at = usize::from(f.at);
            let b = r.frames.get(at + ADDL_AT..at + ADDL_AT + 2)?;
            (
                *r.frames.get(at + offset_of!(CastFrame, part))?,
                *r.frames.get(at + offset_of!(CastFrame, flags))?,
                u16::from_le_bytes([b[0], b[1]]),
            )
        };
        if part != 0 || cast::way_of(addl) != cast::UNSAID {
            return None;
        }
        let (card, face, cost) = self.cast_face(f)?;
        let rows = self.book.casting(card, face);
        let ways = || rows.iter().filter(|c| c.choice());
        ways().next()?;
        // The alternative-cost question is asked first (CR 601.2b, 118.9).
        let alt_first = flags & (cast::flag::FREE | cast::flag::ALT_ASKED) == 0
            && rows.iter().any(|c| c.alternative());
        if alt_first
            || !codes.iter().all(
                |&c| matches!(decode(c), Action::Choose { n } if (n as usize) < ways().count()),
            )
        {
            return None;
        }
        let sum = |p: &[u8; 8]| p.iter().map(|&v| u32::from(v)).sum::<u32>();
        // What the leader paid beyond the cost: the way with the most mana it covers, and of
        // those the first one offered.
        let more = if self.follow.on() {
            let want = self.follow.cost_for(self.out.game_idx, d.seat, purpose)?;
            sum(&want).saturating_sub(sum(&cost))
        } else {
            0
        };
        let mana = |c: u32| match decode(c) {
            Action::Choose { n } => ways().nth(n as usize).map(|w| sum(&w.pips)),
            _ => None,
        };
        (0..codes.len())
            .filter_map(|i| Some((i as u16, mana(codes[i])?)))
            .filter(|&(_, m)| m <= more)
            .min_by_key(|&(_, m)| core::cmp::Reverse(m))
            .map(|(i, _)| i)
    }

    /// The listing position to answer, unposed, for an object pick whose
    /// candidates must all be taken: its minimum still owed covers every one
    /// and no `DONE` is listed. `None` for any other decision.
    pub(super) fn forced_pick(&mut self, d: &Decision, codes: &[u32]) -> Option<u16> {
        if !matches!(d.topic, Topic::Hand | Topic::Permanent) || codes.len() < 2 {
            return None;
        }
        if !codes
            .iter()
            .all(|&c| matches!(decode(c), Action::Choose { .. }))
        {
            return None;
        }
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        let all = match f.kind {
            FrameKind::Choose => {
                let at = usize::from(f.at);
                let min = *r.frames.get(at + offset_of!(FrameChoose, min))?;
                let picked = *r.frames.get(at + offset_of!(FrameChoose, picked))?;
                usize::from(min.saturating_sub(picked)) >= codes.len()
            }
            FrameKind::Activate | FrameKind::Cast => self.cost_takes_all(d, codes.len()),
            _ => false,
        };
        if !all {
            return None;
        }
        self.elided += 1;
        Some(0)
    }

    /// Whether the cost pick `d` (CR 601.2h, 602.2b, 118.12), which lists
    /// `left` candidates, takes every one of them: on a copy of the game each
    /// pick leads to the next one of the same frame, with one fewer to take.
    fn cost_takes_all(&mut self, d: &Decision, left: usize) -> bool {
        self.probe_apply(d, 0, |p, book, rng, mut out| {
            for left in (1..left).rev() {
                let Ok(Outcome::Decision(d2)) = out else {
                    return false;
                };
                let same = (d2.frame, d2.kind, d2.topic) == (d.frame, d.kind, d.topic);
                let mut buf = [0u32; 1024];
                if !same
                    || kick::probe_codes(p, book, rng, &d2, &mut buf) != left
                    || !buf[..left]
                        .iter()
                        .all(|&c| matches!(decode(c), Action::Choose { .. }))
                {
                    return false;
                }
                out = kick::probe_step(p, book, rng, &d2, 0);
            }
            true
        })
    }
}
