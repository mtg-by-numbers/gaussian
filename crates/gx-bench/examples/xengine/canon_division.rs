//! The canonical `DIVISION` of a total divided among targets as a spell is
//! cast, a triggered ability is put on the stack or an ability is activated
//! (CR 601.2d, 602.2b, 603.3d), for `CanonSession`.
//!
//! The engine asks one share per target, in target order, each at least 1 and
//! the last the rest (`cast::announce::share_bounds`). The contract (`canon.rs`
//! "Arrange, division and unless") gives each target one point first and
//! poses only the points above that floor, one `ASSIGN` decision per point
//! over the targets in canonical ref order, so the picks' counts are the
//! shares. The first share ask of a cast poses every such point; the answer to
//! each share ask (this one and the later ones) is the floor plus that
//! target's count. The plan between the asks lives in `divide_plan`: the
//! stack object's `u32` as two `u16`, then the eight shares by target index.

use gx_core::control::{Decision, DecisionKind, FrameKind, Outcome, StepError, Topic, cast};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, kind, owner_flag, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::{EmitStore, stack_word};
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

/// Plan layout in `divide_plan`: the object's two halves, then a share per target.
const HEAD: usize = 2;
const MAX_TARGETS: usize = 8;

impl<P: Program> CanonSession<'_, P> {
    /// Whether `d` is a share ask of a divided cast, triggered ability or
    /// activated ability (CR 601.2d, 602.2b, 603.3d).
    pub(super) fn is_divide_ask(&mut self, d: &Decision) -> bool {
        d.kind == DecisionKind::Choose
            && d.topic == Topic::Announce
            && cast::divide_at(self.g, d.frame).is_some()
    }

    /// Answers one share ask of a divided cast from the `DIVISION` sequence.
    pub(super) fn handle_divide(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let purpose = self.purpose_at(d.frame);
        let Some(idx) = self.divide_answer(&d, &buf[..n], purpose) else {
            if !self.stopped {
                self.stop_with(
                    ExceptionClass::Unencodable,
                    "divided cast share not planned",
                );
            }
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, idx)
    }

    /// The native index of the share the plan gives the target the engine asks
    /// about, planning (and posing the points) first when the cast's first
    /// share is being asked.
    fn divide_answer(&mut self, d: &Decision, codes: &[u32], purpose: u64) -> Option<u16> {
        let (o, cursor) = cast::divide_at(self.g, d.frame)?;
        let is_cast = {
            let r = EmitStore::regions(self.g);
            gx_core::control::frame_at(r.frames, r.control.used, d.frame)
                .is_some_and(|f| f.kind == FrameKind::Cast)
        };
        let mut count = MAX_TARGETS;
        if is_cast {
            let (card, face) = {
                let r = EmitStore::regions(self.g);
                let sl = r.slots.get(usize::from(o.slot))?;
                (sl.card, sl.face)
            };
            let Some((n, modes)) = self
                .book
                .spell(card, face)
                .map(|s| (s.targets.len().min(MAX_TARGETS), s.modes))
            else {
                self.stop_with(ExceptionClass::Unencodable, "divided cast without a spell");
                return None;
            };
            if modes != 0 {
                self.stop_with(ExceptionClass::Unencodable, "modal divided cast");
                return None;
            }
            count = n;
        }
        // A trigger's or activation's targets beyond its own run read `UNCHOSEN`.
        let targets = cast::targets_of(self.g, o, MAX_TARGETS);
        // CR 601.2c: an "up to" target that was not chosen takes no share.
        let live: Vec<usize> = (0..count)
            .filter(|&i| targets[i] != stack_word::UNCHOSEN)
            .collect();
        let first = *live.first()?;
        let key = o.to_u32();
        let fresh = cast::share_of(self.g, o, first) == 0
            || self.divide_plan.len() != HEAD + MAX_TARGETS
            || (u32::from(self.divide_plan[0]) | u32::from(self.divide_plan[1]) << 16) != key;
        if fresh {
            // The first share leaves 1 for each later target, so the largest
            // one offered says what the engine divides, also when the spell
            // reads its amount (`DIVIDE_READ`).
            let most = codes.iter().filter_map(|&c| match decode(c) {
                Action::Choose { n } => u16::try_from(n).ok(),
                _ => None,
            });
            let total = most.max()? + (live.len() - 1) as u16;
            self.plan_division(d, (key, total), &live, &targets, purpose)?;
        }
        let share = *self.divide_plan.get(HEAD + cursor)?;
        let found = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if n == u32::from(share)));
        if found.is_none() {
            self.stop_with(ExceptionClass::Unencodable, "planned share is not offered");
        }
        found.map(|i| i as u16)
    }

    /// Poses the points above the one-each floor (CR 601.2d) and stores the
    /// resulting shares.
    fn plan_division(
        &mut self,
        d: &Decision,
        (key, total): (u32, u16),
        live: &[usize],
        targets: &[u32; MAX_TARGETS],
        purpose: u64,
    ) -> Option<()> {
        let Some(extra) = usize::from(total).checked_sub(live.len()) else {
            self.stop_with(
                ExceptionClass::Unencodable,
                "divided total below its targets",
            );
            return None;
        };
        let mut cands: Vec<Cand> = Vec::with_capacity(live.len());
        for &i in live {
            let t = targets[i];
            let code = if (t as usize) < self.seats {
                pack(act::ASSIGN, 0, seat_ref(t as u8), 0, 0)
            } else {
                let Some((r, owner)) = self
                    .refs
                    .ref_and_owner_of_objref(self.g, ObjRef::from_u32(t))
                else {
                    self.stop_with(ExceptionClass::Unencodable, "divided target has no ref");
                    return None;
                };
                pack(act::ASSIGN, 0, r, 0, owner_flag(owner))
            };
            cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: 0,
            });
        }
        let mut shares = [0u16; MAX_TARGETS];
        for &i in live {
            shares[i] = 1;
        }
        for _ in 0..extra {
            self.cands.clear();
            self.cands.extend_from_slice(&cands);
            let ch = self.pose_canon(d.answerer, kind::DIVISION, purpose)?;
            shares[usize::from(ch.native_idx)] += 1;
        }
        self.divide_plan.clear();
        self.divide_plan.push(key as u16);
        self.divide_plan.push((key >> 16) as u16);
        self.divide_plan.extend_from_slice(&shares);
        Some(())
    }
}
