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
//! * A required additional cost paid one way of two ("sacrifice a creature or
//!   pay {3}{B}", CR 601.2b, 118.8) is no canonical decision in gorge: its
//!   follower settles the way from the mana the cast's payment floated
//!   (`altAddCost`, `canon_shape.go`), so the way is part of the payment, as a
//!   hybrid pip's is (`canon_flex_announce.rs`). The adapter answers
//!   gaussian's ask itself and poses nothing: a leader takes the sacrifice, the
//!   first way listed; a follower takes the mana when the leader's locked cost
//!   holds it.
//! * A pick every candidate of which must be taken ("each player sacrifices
//!   thirteen creatures" with two on the battlefield) has one outcome, so it is
//!   elided like a one-option decision (grain rule 3): gorge asks nothing there.

use std::mem::offset_of;

use gx_core::control::{Decision, FrameKind, FrameRef, Topic, activate, cast, choose, frame_at};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, pack};
use gx_oracle::trace::ExceptionClass;
use gx_prog::spell::leg;
use gx_prog::spell_legs;
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::super::kick;
use super::{Cand, CanonSession};

/// The cast frame's cost-plan `addl` word (05-cost-plan.toml), and its bit
/// for an answered cost choice (`gx-core`'s `cast::ADDL_AT` and
/// `required_cost::ASKED`, both private to the engine).
const ADDL_AT: usize = offset_of!(CastFrame, plan) + 18;
const COST_CHOICE_ASKED: u16 = 1 << 14;

impl<P: Program> CanonSession<'_, P> {
    /// Whether `d` is a plain pay ask (CR 118.1, 608.2c) of the spell now
    /// resolving: the one gorge poses as a mode pick, not as YES / NO.
    pub(super) fn is_spell_pay_ask(&mut self, d: &Decision) -> bool {
        let r = EmitStore::regions(self.g);
        let Some(f) = frame_at(r.frames, r.control.used, d.frame) else {
            return false;
        };
        let ck = (f.kind == FrameKind::Choose)
            .then(|| {
                r.frames
                    .get(usize::from(f.at) + offset_of!(FrameChoose, ckind))
                    .copied()
            })
            .flatten();
        let plain = ck.is_some_and(|c| c & 0x0f == choose::kind::PAY && c & choose::UNLESS == 0);
        // A stack object with no source is a spell; an ability names its source.
        plain
            && zone::segment(r.order, r.zones, r.index, zone::stack(r.n))
                .first()
                .and_then(|&sl| r.slots.get(usize::from(sl)))
                .is_some_and(|s| s.stack_source == 0)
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
        let yes_offered = kick::ask_shape(self.g, d, codes)?;
        let f = self.frame_ref(d.frame)?;
        if !self.book.has_casting() {
            return None;
        }
        let (card, face, _) = self.cast_face(f)?;
        if !self.book.casting(card, face).iter().any(|c| c.kicker()) {
            return None;
        }
        let want = std::mem::take(&mut self.kick.cast) && yes_offered;
        codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if (n != 0) == want))
            .map(|i| i as u16)
    }

    /// The listing position of the answer to a required additional cost paid
    /// one way of two (CR 601.2b, 118.8), which the adapter gives itself (see
    /// the module comment): `CHOOSE 0` the sacrifice, `CHOOSE 1` the mana.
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
        if part != 0 || addl & COST_CHOICE_ASKED != 0 {
            return None;
        }
        let (card, face, cost) = self.cast_face(f)?;
        let rows = self.book.casting(card, face);
        let choice = rows.iter().find(|c| c.choice())?;
        // The alternative-cost question is asked first (CR 601.2b, 118.9).
        let alt_first = flags & (cast::flag::FREE | cast::flag::ALT_ASKED) == 0
            && rows.iter().any(|c| c.alternative());
        if alt_first
            || !codes
                .iter()
                .all(|&c| matches!(decode(c), Action::Choose { n: 0 | 1 }))
        {
            return None;
        }
        let mana = self.follow.on() && {
            let want = self.follow.cost_for(self.out.game_idx, d.seat, purpose)?;
            let sum = |p: &[u8; 8]| p.iter().map(|&v| u32::from(v)).sum::<u32>();
            sum(&want) >= sum(&cost) + sum(&choice.pips)
        };
        codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if (n == 1) == mana))
            .map(|i| i as u16)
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
        let owed = match f.kind {
            FrameKind::Choose => {
                let at = usize::from(f.at);
                let min = *r.frames.get(at + offset_of!(FrameChoose, min))?;
                let picked = *r.frames.get(at + offset_of!(FrameChoose, picked))?;
                usize::from(min.saturating_sub(picked))
            }
            FrameKind::Activate => self.cost_owed(f)?,
            _ => return None,
        };
        if owed < codes.len() {
            return None;
        }
        self.elided += 1;
        Some(0)
    }

    /// The picks still owed by the leg an `Activate` frame is paying at its cost
    /// stage (CR 602.2b, 601.2h): the leg's `n` less the picks counted in the
    /// high nibble of the frame's `part`, read as the engine's `costs::run`
    /// does. A frame that pays a resolving effect's cost (CR 118.12) names a
    /// cost ability. `None` for any other frame state or leg.
    fn cost_owed(&mut self, f: FrameRef) -> Option<usize> {
        if f.pc != activate::stage::COSTS {
            return None;
        }
        let r = EmitStore::regions(self.g);
        let at = usize::from(f.at);
        let routine = r
            .frames
            .get(at + offset_of!(CastFrame, ability)..)?
            .get(..2)?;
        let routine = u16::from_le_bytes([routine[0], routine[1]]);
        let part = *r.frames.get(at + offset_of!(CastFrame, part))?;
        let flags = *r.frames.get(at + offset_of!(CastFrame, flags))?;
        let ab = if flags & activate::flag::COST_ONLY == 0 {
            self.book.ability_by_routine(routine)?
        } else {
            self.book.cost_ability(routine)?
        };
        let l = ab.costs.get(usize::from(part & 15))?;
        matches!(
            l.kind,
            leg::TAP_UNTAPPED
                | leg::SACRIFICE
                | leg::SACRIFICE_OTHER
                | leg::DISCARD
                | spell_legs::EXILE_FROM_GRAVEYARD
                | spell_legs::EXILE_FROM_HAND
        )
        .then(|| usize::from(l.n.saturating_sub(u16::from(part >> 4))))
    }
}
